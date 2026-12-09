//! Atlas fork: the Print dialog follows the printer rules (`pdfcraft_atlas::print_rules`). When it
//! opens it reads the size of the pages to print, preselects the paper and printer the rules give
//! that size, and says why. What the person changes stands for that job. With no rules source
//! (tests of the upstream dialog, the browser) the dialog behaves as it always did.
//!
//! The dialog is `craft::print::ui::HostedPrint`: each pass `print_pass` reads its rows into the
//! draft, [`follow`] lets the rules choose, [`section`] adds the rules' rows, and [`destination`]
//! puts the printer they chose back in the panel. The rows' keys are `atlas.*`, and the dialog's
//! fields list them for automation as they list every row.

use std::collections::BTreeMap;
use std::path::PathBuf;

use craft::print::ui::{Destination, PrintSection, State};
use craft_ui::buttons::Button;
use craft_ui::contract::{Props as _, Show as _, clicked};
use craft_ui::patterns::form_dialogs::{DialogFields, Param, ParamKind};
use craft_ui::runtime::env::Label;
use pdfcraft_atlas::print_rules::{self, Conflict, LoadedRules, Plan, PrinterRules, Selected, SizeGroup, Usual};
use pdfcraft_engine::print::{self, PAPERS, SizeMode};

use super::printer_papers::{self, PaperRead, PaperSwap};
use crate::PdfCraftApp;
use crate::print_ui::{Handling, PrintDraft, PrintStart};

/// The row that chooses between one job per size and one paper for every page.
const JOBS: &str = "atlas.jobs";
/// The check box that sends a job against the rules.
const ANYWAY: &str = "atlas.anyway";
/// The action of the fix for the dialog's printer and paper; a size's is `atlas.fix.<row>`.
const FIX: &str = "atlas.fix";
/// The action of the section's Printer rules… button.
const OPEN_RULES: &str = "atlas.rules";

/// Where the printer rules come from.
#[derive(Clone, Debug)]
pub(crate) enum RulesSource {
    /// The rules file the app and the command line share, read each time Print opens.
    File(PathBuf),
    /// Rules held in memory, for tests.
    Fixed(PrinterRules),
}

impl RulesSource {
    pub(super) fn load(&self) -> LoadedRules {
        match self {
            RulesSource::File(path) => PrinterRules::load(path),
            RulesSource::Fixed(rules) => LoadedRules { rules: rules.clone(), problem: None },
        }
    }
}

/// The app's printer-rules state.
#[derive(Default)]
pub(crate) struct PrintRulesState {
    pub(crate) source: Option<RulesSource>,
    /// Preferences ▸ Printer rules, while it is open.
    pub(crate) editor: Option<super::print_rules_ui::RulesEditor>,
    /// Preferences has asked for the printer list.
    pub(crate) asked_printers: bool,
    /// Stands in for the Windows setting, in tests.
    pub(crate) windows_manages_default: Option<bool>,
    /// Stands in for the printers' drivers, in tests.
    pub(crate) assumed_papers: Option<BTreeMap<String, pdfcraft_atlas::printer_papers::DriverPapers>>,
    /// Drivers being asked which papers they take.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) paper_reads: Vec<(String, std::sync::mpsc::Receiver<Option<pdfcraft_atlas::printer_papers::DriverPapers>>)>,
}

impl PdfCraftApp {
    /// Follow the printer rules in this file (the desktop app's: `print_rules::app_file`).
    pub fn use_print_rules_file(&mut self, path: PathBuf) {
        self.atlas.print.source = Some(RulesSource::File(path));
    }

    /// Follow these printer rules.
    pub fn use_print_rules(&mut self, rules: PrinterRules) {
        self.atlas.print.source = Some(RulesSource::Fixed(rules));
    }

    /// Take this as Windows' "Let Windows manage my default printer" setting, instead of reading it.
    pub fn assume_windows_manages_default_printer(&mut self, manages: bool) {
        self.atlas.print.windows_manages_default = Some(manages);
    }
}

/// One size's job, when mixed page sizes go out separately.
#[derive(Clone, Debug, PartialEq)]
pub struct JobRow {
    /// The size this row is for: its paper, else its size to the point.
    key: (Option<usize>, (i64, i64)),
    /// `None`: the person must choose.
    pub printer: Option<String>,
    pub paper: usize,
    /// The person chose these, so a new plan keeps them.
    printer_picked: bool,
    paper_picked: bool,
    /// Why this printer and paper.
    pub reason: String,
    /// How this choice goes against the rules.
    pub conflict: Option<Conflict>,
    /// The paper this size is meant for, which `paper` differs from when the printer lacks it.
    pub(super) wanted: usize,
    /// The printer doesn't take the paper wanted, so this row uses another.
    pub swapped: bool,
}

impl JobRow {
    /// A row for `group`, keeping what the person chose in `old`.
    fn new(group: &SizeGroup, last_paper: usize, usual: Option<&Usual>, old: &[JobRow]) -> Self {
        // `as` saturates, and sizes are finite and at most what the plan accepted.
        let key = (group.paper, (group.size.0.round() as i64, group.size.1.round() as i64));
        let choice = print_rules::choose(group, last_paper, usual);
        let kept = old.iter().find(|row| row.key == key);
        let printer_picked = kept.is_some_and(|row| row.printer_picked);
        let paper_picked = kept.is_some_and(|row| row.paper_picked);
        let kept_paper = kept.map_or(choice.paper, |row| if row.swapped { row.wanted } else { row.paper });
        let paper = if paper_picked { kept_paper } else { choice.paper };
        JobRow {
            key,
            printer: if printer_picked { kept.and_then(|row| row.printer.clone()) } else { choice.printer },
            paper,
            printer_picked,
            paper_picked,
            reason: choice.reason,
            conflict: None,
            wanted: paper,
            swapped: false,
        }
    }
}

/// What the plan was last made from: it is made again when any of this changes.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    pages: Vec<usize>,
    printers: Vec<String>,
    known: bool,
}

/// The Print dialog's state for following the rules, for one opening of the dialog.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrintRouting {
    /// The rules apply to this print.
    pub active: bool,
    pub rules: PrinterRules,
    /// Why the rules (or some of them) couldn't be read.
    pub rules_problem: Option<String>,
    /// The pages to print, by size.
    pub plan: Plan,
    seen: Option<Seen>,
    /// The printers the dialog lists, copied from it each pass.
    pub printers: Vec<String>,
    /// The system's default printer, of those.
    pub default_printer: Option<String>,
    /// The dialog is reading the printer list.
    pub discovering: bool,
    /// The default printer when a job was last sent, kept across sessions.
    pub default_seen: Option<String>,
    /// The note about Windows moving the default printer has been shown, kept across sessions.
    pub note_shown: bool,
    /// "Let Windows manage my default printer" is on.
    pub windows_manages_default: bool,
    /// Shown once, in the Print dialog this was found in.
    pub default_note: Option<String>,
    /// Why this printer and paper, for the dialog to say.
    pub reason: Option<String>,
    /// No printer may be assumed: Print waits until one is chosen.
    pub must_choose: bool,
    /// The paper before the rules chose one, which is what "last used" still means until a job
    /// is sent on the rules' paper.
    pub last_used_paper: usize,
    /// The paper the rules last put in the dialog.
    pub(super) applied_paper: Option<usize>,
    /// The person changed the paper for this job.
    pub paper_changed: bool,
    /// The layout the rules last put in the dialog.
    pub(super) applied_layout: Option<(Handling, SizeMode)>,
    /// The layout before the rules chose Actual size, given back to a job they don't choose it for.
    layout_before: Option<(Handling, SizeMode)>,
    /// The person changed the layout for this job.
    pub(super) layout_changed: bool,
    /// A job went out on the dialog's paper.
    sent: bool,
    /// How the selected printer and paper go against the rules.
    pub conflict: Option<Conflict>,
    /// The warnings the person chose to print past ("Print anyway"). A new warning asks again.
    pub anyway: Option<Vec<Conflict>>,
    /// Mixed page sizes go out as one job per size, on these rows' printers and papers.
    pub split: bool,
    /// The person chose to put every page on one paper instead.
    pub one_paper: bool,
    /// Per size, in the plan's order, while the pages are of mixed sizes.
    pub rows: Vec<JobRow>,
    /// What each printer's driver says it takes, kept between openings of the dialog.
    pub printer_papers: BTreeMap<String, PaperRead>,
    /// Printers to ask about.
    pub papers_to_read: Vec<String>,
    /// The paper was switched for one this printer takes.
    pub paper_swap: Option<PaperSwap>,
}

impl PrintRouting {
    /// The paper to remember as the last one used: what the rules put in the dialog doesn't count
    /// until a job is sent on it. So the setting keeps meaning what the person last used.
    pub(crate) fn paper_to_remember(&self, paper: usize) -> usize {
        if self.active && self.applied_paper.is_some() && !self.paper_changed && !self.sent { self.last_used_paper } else { paper }
    }

    /// The layout to start the next print from, likewise.
    pub(crate) fn layout_to_remember(&self) -> Option<(Handling, SizeMode)> {
        if self.active && !self.layout_changed { self.layout_before } else { None }
    }
}

/// The draft as the settings keep it: what the rules preselected isn't the paper or the sizing
/// last used.
pub(crate) fn remembered(d: &PrintDraft) -> PrintDraft {
    let mut kept = d.clone();
    kept.paper = d.routing.paper_to_remember(d.paper);
    if let Some((_, size)) = d.routing.layout_to_remember() {
        kept.size = size;
    }
    kept
}

/// Read back the default printer when a job was last sent, and whether its note was shown.
pub(crate) fn restore(routing: &mut PrintRouting, settings: &crate::settings::Print) {
    if let Some(printer) = &settings.print_default_seen {
        routing.default_seen = Some(printer.clone());
    }
    if let Some(shown) = settings.print_default_note_shown {
        routing.note_shown = shown;
    }
}

/// Print has opened: start following the rules, when there are any to follow. The pages decide the
/// printer and paper; the printer used last only stands in for office-size pages no rule covers.
pub(crate) fn on_open(app: &mut PdfCraftApp) {
    // Preferences reads the file again next time, in case it changed.
    app.atlas.print.editor = None;
    let manages = app.atlas.print.windows_manages_default.unwrap_or_else(windows_manages_default);
    let Some(source) = &app.atlas.print.source else { return };
    let loaded = source.load();
    let printer_papers = printer_papers::reads_on_open(app);
    let d = &mut app.print_draft;
    d.paper = d.routing.paper_to_remember(d.paper);
    if let Some((handling, size)) = d.routing.layout_to_remember() {
        d.handling = handling;
        d.size = size;
    }
    d.printer_picked = false;
    d.routing = PrintRouting {
        active: true,
        rules: loaded.rules,
        rules_problem: loaded.problem,
        last_used_paper: d.paper,
        default_seen: d.routing.default_seen.take(),
        note_shown: d.routing.note_shown,
        windows_manages_default: manages,
        printer_papers,
        ..PrintRouting::default()
    };
}

/// The dialog's printer list, as the rules read it: copied into the draft at the start of a pass.
pub(crate) fn see_printers(d: &mut PrintDraft, state: &State) {
    let r = &mut d.routing;
    if !r.active {
        return;
    }
    r.printers = state.printers.iter().map(|p| p.name.clone()).collect();
    r.default_printer = state.printers.iter().find(|p| p.default).map(|p| p.name.clone());
    r.discovering = state.discovering();
}

/// A pass of the Print dialog, after its rows were read into the draft: keep the printer the rules
/// chose unless the person chose another (the dialog puts its default in place of a printer it
/// doesn't list), apply the rules' own rows and fixes, and choose again. `before` is the draft's
/// printer before the pass, `chosen` whether the person picked a printer in it. Whether the rules
/// are followed, so the printer's remembered setup isn't brought back over their choice.
pub(crate) fn follow(
    d: &mut PrintDraft,
    before: &Option<String>,
    chosen: bool,
    (fields, edited): (&DialogFields, &[String]),
    action: Option<&str>,
    sizes: &[(f64, f64)],
    labels: &[String],
) -> bool {
    if !d.routing.active {
        return false;
    }
    if !chosen && d.printer != *before {
        d.printer = before.clone();
    }
    if chosen && splitting(d) {
        // A printer picked for the whole job: every page goes on one paper, on that printer.
        set_split(d, false);
        d.printer_picked = true;
    }
    read_rows(d, fields, edited);
    update(d, sizes, labels);
    match action {
        Some(FIX) => {
            if let Some((printer, paper)) = d.routing.conflict.as_ref().and_then(|c| c.fix.clone()) {
                apply_fix(d, printer, paper);
            }
        }
        Some(action) => {
            if let Some(i) = action.strip_prefix("atlas.fix.").and_then(|i| i.parse::<usize>().ok()) {
                fix_row(d, i);
            }
        }
        None => {}
    }
    update(d, sizes, labels);
    true
}

/// The rules' own rows the person changed.
fn read_rows(d: &mut PrintDraft, fields: &DialogFields, edited: &[String]) {
    let on = |key: &str| edited.iter().any(|e| e == key);
    if on(JOBS) {
        let split = match fields.text(JOBS) {
            Some("split") => Some(true),
            Some("one") => Some(false),
            _ => None,
        };
        if let Some(split) = split.filter(|split| *split != d.routing.split) {
            set_split(d, split);
        }
    }
    for (i, row) in d.routing.rows.iter_mut().enumerate() {
        let key = row_key(i, "printer");
        if on(&key)
            && let Some(printer) = fields.text(&key).filter(|p| !p.is_empty())
            && row.printer.as_deref() != Some(printer)
        {
            row.printer = Some(printer.to_owned());
            row.printer_picked = true;
        }
        let key = row_key(i, "paper");
        if on(&key)
            && let Some(paper) = fields.text(&key).and_then(paper_index)
            && paper != row.paper
        {
            row.paper = paper;
            row.paper_picked = true;
            row.swapped = false;
        }
    }
    if on(ANYWAY) {
        d.routing.anyway = (fields.bool(ANYWAY) == Some(true)).then(|| conflicts(&d.routing));
    }
}

/// The key of a size's row: `atlas.size.<row>.printer`.
fn row_key(row: usize, what: &str) -> String {
    format!("atlas.size.{row}.{what}")
}

/// The [`PAPERS`] index of a paper by its full name.
fn paper_index(name: &str) -> Option<usize> {
    PAPERS.iter().position(|(paper, _)| *paper == name)
}

/// Each pass of the dialog: notice what the person changed, and choose again when the pages to
/// print or the printers changed.
pub(crate) fn update(d: &mut PrintDraft, sizes: &[(f64, f64)], labels: &[String]) {
    if !d.routing.active {
        return;
    }
    if d.routing.applied_paper.is_some_and(|paper| paper != d.paper) {
        d.routing.paper_changed = true;
    }
    if d.routing.applied_layout.is_some_and(|layout| layout != (d.handling, d.size)) {
        d.routing.layout_changed = true;
    }
    // A selection that isn't valid yet (a range being typed) keeps the last plan.
    if let Ok(settings) = d.settings(sizes.len(), labels) {
        let seen = Seen { pages: settings.pages, printers: d.routing.printers.clone(), known: printers_known(d) };
        if d.routing.seen.as_ref() != Some(&seen) {
            let names: Vec<&str> = seen.printers.iter().map(String::as_str).collect();
            d.routing.plan = print_rules::plan(sizes, &seen.pages, &d.routing.rules, seen.known.then_some(names.as_slice()));
            d.routing.seen = Some(seen);
            apply(d);
        }
    }
    // Booklets and the like put pages on other papers on purpose: one job, on one paper.
    if d.routing.split && d.handling != Handling::Size {
        set_split(d, false);
    }
    printer_papers::fit(d);
    d.routing.conflict = if splitting(d) { None } else { selected_conflict(d) };
    note_default_printer(d);
    refresh_row_conflicts(d);
    // A confirmation answers the warnings it was given for, not new ones.
    let now = conflicts(&d.routing);
    if now.is_empty() || d.routing.anyway.as_ref().is_some_and(|confirmed| *confirmed != now) {
        d.routing.anyway = None;
    }
}

/// Say once if Windows has moved the default printer since a job was last sent.
fn note_default_printer(d: &mut PrintDraft) {
    let r = &mut d.routing;
    if r.discovering || r.default_note.is_some() {
        return;
    }
    r.default_note =
        print_rules::default_printer_note(r.windows_manages_default, r.default_seen.as_deref(), r.default_printer.as_deref(), r.note_shown);
    r.note_shown |= r.default_note.is_some();
}

/// Whether "Let Windows manage my default printer" is on: it is unless `LegacyDefaultPrinterMode`
/// says otherwise. Read only: Atlas PDF doesn't change it.
#[cfg(target_os = "windows")]
fn windows_manages_default() -> bool {
    use winsafe::{HKEY, RegistryValue, co::RRF};
    let key = "Software\\Microsoft\\Windows NT\\CurrentVersion\\Windows";
    !matches!(HKEY::CURRENT_USER.RegGetValue(Some(key), Some("LegacyDefaultPrinterMode"), RRF::RT_REG_DWORD), Ok(RegistryValue::Dword(1)))
}

#[cfg(not(target_os = "windows"))]
fn windows_manages_default() -> bool {
    false
}

/// Send each size to its printer, or everything on one paper.
fn set_split(d: &mut PrintDraft, split: bool) {
    d.routing.one_paper = !split;
    d.printer_picked = false;
    d.routing.paper_changed = false;
    d.routing.paper_swap = None;
    // Planned again on the next update.
    d.routing.seen = None;
    if split && d.handling != Handling::Size {
        d.handling = Handling::Size;
    }
}

fn refresh_row_conflicts(d: &mut PrintDraft) {
    let known = printers_known(d);
    let r = &mut d.routing;
    let names: Vec<&str> = r.printers.iter().map(String::as_str).collect();
    for (row, group) in r.rows.iter_mut().zip(&r.plan.groups) {
        row.conflict = row.printer.as_deref().and_then(|printer| {
            let selected = Selected { printer, paper: row.paper, one_page_per_sheet: true };
            let conflict = print_rules::conflict(Some(group), selected, &r.rules, known.then_some(names.as_slice()));
            conflict.filter(|conflict| !(row.swapped && fix_is(conflict, printer, row.wanted)))
        });
    }
}

/// The rules only want what this printer doesn't take, so their fix would change nothing.
fn fix_is(conflict: &Conflict, printer: &str, paper: usize) -> bool {
    conflict.fix.as_ref().is_some_and(|(wanted, wanted_paper)| wanted == printer && *wanted_paper == paper)
}

/// Every warning the dialog shows: the dialog's printer and paper, or each size's.
fn conflicts(r: &PrintRouting) -> Vec<Conflict> {
    r.conflict.iter().chain(r.rows.iter().filter(|_| r.split).filter_map(|row| row.conflict.as_ref())).cloned().collect()
}

/// The settings for one size's job: Actual size for wide-format drawings until the person changes
/// the size, scaled to fit on a paper other than the one wanted, otherwise as the dialog has it.
fn row_settings(base: &print::Settings, group: &SizeGroup, row: &JobRow, layout_changed: bool) -> Option<print::Settings> {
    let paper = PAPERS.get(row.paper)?.1;
    let layout = match (layout_changed, row.swapped, group.wide_format()) {
        (true, ..) => base.layout,
        (false, true, _) => print::Layout::Size(SizeMode::Fit),
        (false, false, true) => print::Layout::Size(SizeMode::Actual),
        (false, false, false) => base.layout,
    };
    Some(print::Settings { pages: group.pages.clone(), paper, layout, ..base.clone() })
}

/// The sheets the dialog's settings make: per size when the sizes go out separately, so the
/// preview shows each on its own paper.
pub(crate) fn sheets_to_print(d: &PrintDraft, sizes: &[(f64, f64)], settings: &print::Settings) -> Result<Vec<print::Sheet>, print::PrintError> {
    if !splitting(d) {
        return print::layout(sizes, settings);
    }
    let mut sheets = Vec::new();
    for (group, row) in d.routing.plan.groups.iter().zip(&d.routing.rows) {
        let Some(settings) = row_settings(settings, group, row, d.routing.layout_changed) else { continue };
        sheets.extend(print::layout(sizes, &settings)?);
    }
    Ok(sheets)
}

/// Send one job per size, when that is what the dialog holds. `None` when it isn't. Everything is
/// laid out before anything is sent, so a size that can't be leaves no jobs behind. A job is only
/// sent to the printer its row names.
pub(crate) fn print_split(app: &mut PdfCraftApp) -> Option<Result<PrintStart, String>> {
    splitting(&app.print_draft).then(|| send_split(app))
}

fn send_split(app: &mut PdfCraftApp) -> Result<PrintStart, String> {
    let none = || "There is no document to print.".to_string();
    let (_, id) = app.active_ids().ok_or_else(none)?;
    let doc = app.session.get(id).ok_or_else(none)?;
    let name = doc.name.clone();
    let labels: Vec<String> = doc.info.pages.iter().map(|p| p.label.clone()).collect();
    let sizes: Vec<(f64, f64)> = doc.info.pages.iter().map(|p| (f64::from(p.width), f64::from(p.height))).collect();
    let base = app.print_draft.settings(sizes.len(), &labels)?;
    note_default_before_send(&mut app.print_draft);
    let routing = &app.print_draft.routing;
    let mut jobs = Vec::new();
    for (group, row) in routing.plan.groups.iter().zip(&routing.rows) {
        let printer = row.printer.clone().ok_or_else(|| "Choose a printer for every size first.".to_string())?;
        let settings = row_settings(&base, group, row, routing.layout_changed).ok_or_else(|| "A size has no paper to print on.".to_string())?;
        let bytes = app.session.print_pdf(id, &settings).map_err(|e| e.to_string())?;
        let mut job = app.print_draft.job(&group.job_title(&name));
        job.printer = Some(printer.clone());
        job.options.retain(|(key, _)| key != "media");
        job.options.extend(print::media_option(row.paper));
        // CUPS is told which way the sheets run, as for the dialog's own job.
        if let Ok(sheets) = print::layout(&sizes, &settings) {
            print::add_cups_orientation(&mut job.options, &sheets);
        }
        jobs.push((printer, bytes, job));
    }
    for (printer, bytes, job) in jobs {
        app.send_to_printer(printer, bytes, job)?;
    }
    Ok(PrintStart::Sent)
}

/// Whether the printer list can be believed: until the first one is in, no printer can be called
/// missing.
fn printers_known(d: &PrintDraft) -> bool {
    !d.routing.discovering || !d.routing.printers.is_empty()
}

/// How the dialog's printer and paper go against the rules. Save as PDF goes against nothing.
fn selected_conflict(d: &PrintDraft) -> Option<Conflict> {
    let printer = d.printer.as_deref()?;
    let names: Vec<&str> = d.routing.printers.iter().map(String::as_str).collect();
    let selected = Selected { printer, paper: d.paper, one_page_per_sheet: d.handling == Handling::Size };
    let conflict = print_rules::conflict(d.routing.plan.single(), selected, &d.routing.rules, printers_known(d).then_some(names.as_slice()))?;
    let cant_work = d.routing.paper_swap.as_ref().is_some_and(|swap| fix_is(&conflict, printer, swap.from()));
    (!cant_work).then_some(conflict)
}

/// The one-click fix: the printer and paper the rules want, as if they had chosen them.
pub(super) fn apply_fix(d: &mut PrintDraft, printer: String, paper: usize) {
    d.routing.paper_swap = None;
    d.printer = Some(printer);
    d.printer_picked = false;
    d.paper = paper;
    d.paper_before_label = None;
    d.routing.paper_changed = false;
    d.routing.applied_paper = Some(paper);
    if d.routing.plan.single().is_some_and(print_rules::SizeGroup::wide_format) && d.handling == Handling::Size {
        d.size = SizeMode::Actual;
    }
    d.routing.layout_changed = false;
    d.routing.applied_layout = Some((d.handling, d.size));
    d.routing.conflict = None;
}

/// A size's fix: the printer and paper the rules want for it.
fn fix_row(d: &mut PrintDraft, i: usize) {
    let Some(row) = d.routing.rows.get_mut(i) else { return };
    let Some((printer, paper)) = row.conflict.as_ref().and_then(|c| c.fix.clone()) else { return };
    row.printer = Some(printer);
    row.paper = paper;
    row.printer_picked = false;
    row.paper_picked = false;
    row.swapped = false;
}

/// Put the plan's choice in the dialog, except what the person has changed for this job.
fn apply(d: &mut PrintDraft) {
    let last = d.routing.last_used_paper;
    let Some(group) = d.routing.plan.single() else {
        apply_mixed(d);
        return;
    };
    d.routing.split = false;
    d.routing.rows.clear();
    let choice = print_rules::choose(group, last, usual(d).as_ref());
    d.routing.reason = Some(choice.reason);
    d.routing.must_choose = choice.printer.is_none();
    if !d.printer_picked {
        d.printer = choice.printer;
    }
    if !d.routing.paper_changed {
        d.paper = choice.paper;
        d.paper_before_label = None;
        d.routing.applied_paper = Some(choice.paper);
        d.routing.paper_swap = None;
    }
    if d.routing.layout_changed {
        return;
    }
    if choice.actual {
        if d.routing.layout_before.is_none() {
            d.routing.layout_before = Some((d.handling, d.size));
        }
        (d.handling, d.size) = (Handling::Size, SizeMode::Actual);
        d.routing.applied_layout = Some((d.handling, d.size));
    } else if let Some((handling, size)) = d.routing.layout_before.take() {
        (d.handling, d.size) = (handling, size);
        d.routing.applied_layout = None;
    }
}

/// The printer for office-size pages no rule covers: the office printer printed to last, else the
/// system default. Nothing until the printer list is in.
fn usual(d: &PrintDraft) -> Option<Usual> {
    let r = &d.routing;
    let installed: Vec<&str> = r.printers.iter().map(String::as_str).collect();
    print_rules::usual_printer(&r.rules, d.setups.iter().map(|(printer, _)| printer.as_str()), r.default_printer.as_deref(), &installed)
}

/// Pages of several sizes: one job per size, unless the person chose one paper or the layout puts
/// pages on other papers on purpose. Never scaled to one size without being asked.
fn apply_mixed(d: &mut PrintDraft) {
    let r = &mut d.routing;
    if !r.plan.is_mixed() {
        r.reason = None;
        r.must_choose = false;
        r.split = false;
        r.rows.clear();
        return;
    }
    r.split = !r.one_paper && r.plan.can_split() && d.handling == Handling::Size;
    if r.applied_layout.is_none() {
        r.applied_layout = Some((d.handling, d.size));
    }
    let old = std::mem::take(&mut r.rows);
    if r.plan.can_split() {
        let usual = usual(d);
        let r = &mut d.routing;
        r.rows = r.plan.groups.iter().map(|group| JobRow::new(group, r.last_used_paper, usual.as_ref(), &old)).collect();
    }
    let r = &mut d.routing;
    r.reason = Some(format!("Mixed page sizes: {}.", r.plan.breakdown()));
    r.must_choose = !r.split;
    if !d.printer_picked {
        d.printer = None;
    }
    if !r.split && !r.paper_changed {
        d.paper = r.last_used_paper;
        d.paper_before_label = None;
        r.applied_paper = Some(d.paper);
        r.paper_swap = None;
    }
}

/// Mixed page sizes are going out as one job per size.
pub(crate) fn splitting(d: &PrintDraft) -> bool {
    d.routing.active && d.routing.split
}

/// The person hasn't chosen a printer and the rules can't: the dialog asks.
pub(crate) fn must_choose(d: &PrintDraft) -> bool {
    d.routing.active && d.routing.must_choose && d.printer.is_none() && !d.printer_picked
}

/// Why Print can't go ahead yet: a printer to choose, or a warning to answer.
pub(crate) fn refusal(d: &PrintDraft) -> Option<&'static str> {
    if !d.routing.active {
        return None;
    }
    if must_choose(d) || (splitting(d) && d.routing.rows.iter().any(|row| row.printer.is_none())) {
        return Some("Choose a printer first.");
    }
    (!conflicts(&d.routing).is_empty() && d.routing.anyway.is_none())
        .then_some("This goes against the printer rules. Use the printer they name, or tick Print anyway.")
}

/// Print can't go ahead yet.
pub(crate) fn blocks_print(d: &PrintDraft) -> bool {
    refusal(d).is_some()
}

/// The panel's printer while the rules are followed: the one they chose, "Select a printer" while
/// one must be chosen, and the first size's printer while each size goes to its own. `None` when
/// the rules aren't followed.
pub(crate) fn destination(d: &PrintDraft) -> Option<Destination> {
    if !d.routing.active {
        return None;
    }
    Some(if splitting(d) {
        Destination::Printer(d.routing.rows.first().and_then(|row| row.printer.clone()).unwrap_or_default())
    } else {
        match &d.printer {
            Some(printer) => Destination::Printer(printer.clone()),
            None if must_choose(d) => Destination::Printer(String::new()),
            None => Destination::File,
        }
    })
}

/// A job is going out with what the dialog holds.
pub(crate) fn before_send(d: &mut PrintDraft) {
    if !d.routing.active {
        return;
    }
    d.routing.sent = true;
    note_default_before_send(d);
}

/// Remember the default printer as a job leaves, to see later whether Windows moved it. Atlas PDF
/// names the printer in every job and never sets the default.
fn note_default_before_send(d: &mut PrintDraft) {
    d.routing.default_seen = d.routing.default_printer.clone();
}

/// Printer rules… : Print closes and Preferences opens at the rules. Whether `action` was it.
pub(crate) fn open_rules(app: &mut PdfCraftApp, ctx: &egui::Context, action: &str) -> bool {
    if action != OPEN_RULES {
        return false;
    }
    app.dialogs.cancel::<craft::print::ui::HostedPrint>(ctx);
    app.open_preferences_at(super::print_rules_ui::PAGE);
    true
}

fn lbl(text: impl Into<String>) -> Label {
    Label::from(text.into())
}

/// A line the dialog says, under `key`.
fn note(key: impl Into<String>, text: impl Into<String>) -> Param {
    Param::read_only_text(key, Label::default(), lbl(text)).full_width()
}

/// A push button that files `action` as the dialog's action.
fn button(key: impl Into<String>, action: String, text: String) -> Param {
    let caption = lbl(text);
    Param::custom(key, Label::default(), move |ui, _, cx| {
        let shown = Button::new(caption.clone()).id_salt(action.as_str()).show(ui);
        if clicked(&shown) {
            cx.request_action(action.clone());
        }
        shown.response
    })
    .full_width()
}

/// The dialog's rows for the printer rules: why this printer and paper, the jobs of mixed sizes,
/// and the warning before a job goes against the rules. `None` when the rules aren't followed.
pub(crate) fn section(d: &PrintDraft) -> Option<PrintSection> {
    let r = &d.routing;
    if !r.active {
        return None;
    }
    let mut params = Vec::new();
    if let Some(reason) = &r.reason {
        params.push(note("atlas.reason", reason.as_str()));
    }
    if let Some(swap) = &r.paper_swap {
        params.push(note("atlas.swap", swap.note()));
    }
    if r.must_choose && d.printer_picked {
        params.push(note("atlas.chosen", "You chose this printer for this job."));
    }
    if let Some(problem) = &r.rules_problem {
        params.push(note("atlas.problem", problem.as_str()));
    }
    if let Some(default_note) = &r.default_note {
        params.push(note("atlas.default_note", default_note.as_str()));
    }
    mixed_rows(d, &mut params);
    if let Some(conflict) = &r.conflict {
        params.push(note("atlas.conflict", conflict.message.as_str()));
        if let Some(label) = conflict.fix_label() {
            params.push(button("atlas.fix_button", FIX.to_string(), label));
        }
    }
    if !conflicts(r).is_empty() {
        let label = if splitting(d) { format!("Send {} jobs anyway", r.rows.len()) } else { "Print anyway".to_string() };
        params.push(Param::new(ANYWAY, lbl(label), ParamKind::bool(false)).tooltip(lbl("Send the job as it is, against the printer rules")));
    }
    let section = PrintSection::new(lbl("Printer rules"), params).button(OPEN_RULES, lbl("Printer rules…"), true);
    Some(section)
}

/// The mixed-size breakdown: one row per size with its printer and paper, or the choice to put
/// every page on one paper.
fn mixed_rows(d: &PrintDraft, params: &mut Vec<Param>) {
    let r = &d.routing;
    if !r.plan.is_mixed() {
        return;
    }
    let jobs = r.plan.groups.len();
    let mut options = Vec::new();
    if r.plan.can_split() {
        options.push(("split".to_string(), lbl(format!("Send each size to its printer ({jobs} separate jobs)"))));
    } else {
        params.push(note(
            "atlas.too_many",
            format!("These pages have too many sizes to send apart ({jobs}). Choose one paper for them all, or print fewer pages."),
        ));
    }
    options.push(("one".to_string(), lbl("Print every page on one paper")));
    let current = if r.split { "split" } else { "one" };
    let mut jobs_row = Param::new(JOBS, lbl("Mixed page sizes"), ParamKind::radio(options, Some(current.to_string())));
    if r.plan.can_split() && d.handling != Handling::Size {
        jobs_row = jobs_row.disabled_option("split", lbl("Booklets, posters and pages per sheet print as one job on one paper"));
    }
    params.push(jobs_row);
    if !r.split {
        params.push(note(
            "atlas.one_paper",
            "Pages of other sizes are scaled or cut to fit that paper, as Page Sizing & Handling says. The paper shown is the last one used.",
        ));
        return;
    }
    for (i, (group, row)) in r.plan.groups.iter().zip(&r.rows).enumerate() {
        let size = group.size_name();
        params.push(Param::section(lbl(format!("{} {size}", print_rules::page_count(group.pages.len())))));
        let current = row.printer.clone().unwrap_or_default();
        let mut printers: Vec<(String, Label)> = Vec::new();
        if current.is_empty() {
            printers.push((String::new(), lbl("Choose a printer…")));
        }
        printers.extend(r.printers.iter().map(|name| (name.clone(), lbl(name.as_str()))));
        if !current.is_empty() && !r.printers.contains(&current) {
            printers.push((current.clone(), lbl(format!("{current} (not installed)"))));
        }
        let mut printer = Param::new(row_key(i, "printer"), lbl(format!("Printer for {size}")), ParamKind::choice(printers, Some(current.clone())));
        if current.is_empty() {
            printer = printer.disabled_option("", lbl("Choose the printer for this size"));
        }
        params.push(printer);
        let offered = printer_papers::offered_papers(&r.printer_papers, row.printer.as_deref(), row.paper);
        let papers = offered.iter().filter_map(|i| PAPERS.get(*i)).map(|(name, _)| (name.to_string(), lbl(*name))).collect();
        let shown = PAPERS.get(row.paper).map_or(String::new(), |(name, _)| name.to_string());
        params.push(Param::new(row_key(i, "paper"), lbl(format!("Paper for {size}")), ParamKind::choice(papers, Some(shown))));
        if row.swapped {
            params.push(note(row_key(i, "swap"), printer_papers::note(row.wanted, row.paper, !r.layout_changed)));
        }
        if row.printer.is_none() || group.paper.is_none() {
            params.push(note(row_key(i, "reason"), row.reason.as_str()));
        }
        if let Some(conflict) = &row.conflict {
            params.push(note(row_key(i, "conflict"), conflict.message.as_str()));
            if let Some(label) = conflict.fix_label() {
                params.push(button(row_key(i, "fix"), format!("{FIX}.{i}"), label));
            }
        }
    }
    if !r.layout_changed {
        params.push(note("atlas.wide", "Wide-format sizes print at Actual size until you change Size. Others follow Size."));
    }
    params.push(note("atlas.jobs_note", format!("Print sends {} jobs, one for each size.", r.rows.len())));
}

/// The values of the rules' rows, for the dialog's fields.
pub(crate) fn fields(d: &PrintDraft, f: &mut DialogFields) {
    let r = &d.routing;
    if !r.active {
        return;
    }
    f.set(JOBS, if r.split { "split" } else { "one" });
    for (i, row) in r.rows.iter().enumerate() {
        f.set(row_key(i, "printer"), row.printer.clone().unwrap_or_default());
        f.set(row_key(i, "paper"), PAPERS.get(row.paper).map_or(String::new(), |(name, _)| name.to_string()));
    }
    f.set(ANYWAY, r.anyway.is_some());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each size previews on its own paper, at its own size: nothing is scaled to one.
    #[test]
    fn separate_jobs_keep_every_page_at_its_own_size() {
        let sizes = [(1296.0, 1728.0), (612.0, 792.0), (1728.0, 2592.0)];
        let labels: Vec<String> = ["1", "2", "3"].map(String::from).to_vec();
        let mut d = PrintDraft::default();
        d.routing.active = true;
        d.routing.rules = PrinterRules::starter();
        update(&mut d, &sizes, &labels);
        assert!(splitting(&d));
        let settings = d.settings(3, &labels).unwrap();
        let sheets = sheets_to_print(&d, &sizes, &settings).unwrap();
        assert_eq!(sheets.iter().map(|s| s.size).collect::<Vec<_>>(), sizes);
        let scale = |i: usize| sheets[i].placed[0].matrix.0[0];
        assert_eq!((scale(0), scale(2)), (1.0, 1.0), "wide-format pages at actual size");
    }

    /// Actual size is only the default: a Size the person chooses applies to every job.
    #[test]
    fn a_size_chosen_by_hand_applies_to_the_wide_format_jobs_too() {
        let sizes = [(1296.0, 1728.0), (612.0, 792.0)];
        let labels: Vec<String> = ["1", "2"].map(String::from).to_vec();
        let mut d = PrintDraft::default();
        d.routing.active = true;
        d.routing.rules = PrinterRules::starter();
        update(&mut d, &sizes, &labels);
        d.size = SizeMode::Custom(50.0);
        d.custom_scale = 50.0;
        update(&mut d, &sizes, &labels);
        assert!(d.routing.layout_changed);
        let settings = d.settings(2, &labels).unwrap();
        let sheets = sheets_to_print(&d, &sizes, &settings).unwrap();
        assert_eq!(sheets[0].placed[0].matrix.0[0], 0.5);
    }

    #[test]
    fn the_rules_choice_is_not_remembered_as_the_last_paper_until_it_is_used() {
        let mut routing = PrintRouting { active: true, last_used_paper: 3, applied_paper: Some(9), ..PrintRouting::default() };
        assert_eq!(routing.paper_to_remember(9), 3, "only preselected");
        routing.sent = true;
        assert_eq!(routing.paper_to_remember(9), 9, "printed on it");
        routing.sent = false;
        routing.paper_changed = true;
        assert_eq!(routing.paper_to_remember(7), 7, "picked by hand");
        assert_eq!(PrintRouting::default().paper_to_remember(7), 7, "no rules: the upstream setting");
    }
}
