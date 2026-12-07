//! Atlas fork: Preferences ▸ Printer rules, which paper goes to which printer. Each change is saved
//! at once to the file the Print dialog and the command line read, so the window's OK and Cancel
//! don't apply to it.

use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::{Shade, Text};
use craft::ui::layout_components::Row;
use craft::ui::patterns::preferences::PageSpec;
use craft::ui::pickers::Select;
use pdfcraft_atlas::print_rules::{PrinterRule, PrinterRules};
use pdfcraft_engine::print::PAPERS;

use super::print_routing::RulesSource;
use crate::PdfCraftApp;

/// The page's id among the Preferences pages.
pub(crate) const PAGE: &str = "atlas.print_rules";

/// The rules being edited.
#[derive(Default)]
pub(crate) struct RulesEditor {
    /// A row with no printer yet stays here, and out of the file, until it has one.
    rows: Vec<PrinterRule>,
    /// Why the rules couldn't be read or saved.
    problem: Option<String>,
}

/// The Printer rules page, when the app follows printer rules.
pub(crate) fn page(app: &PdfCraftApp) -> Option<PageSpec<'static>> {
    app.atlas.print.source.as_ref()?;
    Some(PageSpec::custom(PAGE, "Printer rules").keywords("printer rules paper size plotter wide-format route"))
}

/// Save the complete rows.
fn save(source: &mut RulesSource, rows: &[PrinterRule]) -> Result<(), String> {
    let rules = PrinterRules { rules: rows.iter().filter(|rule| !rule.printer.is_empty()).cloned().collect() };
    match source {
        RulesSource::Fixed(fixed) => {
            *fixed = rules;
            Ok(())
        }
        #[cfg(not(target_arch = "wasm32"))]
        RulesSource::File(path) => {
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
            }
            craft::atomic::atomic_write(path, rules.to_json().as_bytes()).map_err(|e| e.to_string())
        }
        #[cfg(target_arch = "wasm32")]
        RulesSource::File(_) => Err("a browser has no settings folder".to_string()),
    }
}

/// Save `rows` to the app's rules, saying on the page what went wrong.
fn commit(app: &mut PdfCraftApp, rows: Vec<PrinterRule>) {
    let Some(source) = app.atlas.print.source.as_mut() else { return };
    let problem = save(source, &rows).err().map(|e| format!("The printer rules couldn't be saved: {e}"));
    app.atlas.print.editor = Some(RulesEditor { rows, problem });
}

/// The page's Reset: the starting rules, saved.
pub(crate) fn restore_starter(app: &mut PdfCraftApp) {
    commit(app, PrinterRules::starter().rules);
}

/// What a press on the page asks for, applied once it is drawn.
enum Change {
    Paper(usize, String),
    Printer(usize, String),
    Remove(usize),
    Add,
    Restore,
}

/// The Printer rules page. Nothing without a rules source.
pub(crate) fn show(ui: &mut egui::Ui, app: &mut PdfCraftApp) {
    let Some(source) = app.atlas.print.source.clone() else { return };
    list_printers_once(app);
    let installed: Vec<String> = app.print_tasks.listed.iter().map(|p| p.name.clone()).collect();
    // An empty list may be one still being read: no printer is called missing until one is in.
    let known = !installed.is_empty();
    let editor = app.atlas.print.editor.get_or_insert_with(|| {
        let loaded = source.load();
        RulesEditor { rows: loaded.rules.rules, problem: loaded.problem }
    });
    Text::new("Which printer each paper size goes to. Print reads the size from the PDF and preselects these.").shade(Shade::Muted).show(ui);
    let papers: Vec<Entry<String>> = PAPERS.iter().map(|(name, _)| Entry::new((*name).to_string(), *name)).collect();
    let mut change = None;
    for (i, rule) in editor.rows.iter().enumerate() {
        let number = i + 1;
        let mut printers: Vec<Entry<String>> = installed.iter().map(|name| Entry::new(name.clone(), name.clone())).collect();
        if !rule.printer.is_empty() && !installed.contains(&rule.printer) {
            let shown = if known { format!("{} (not installed)", rule.printer) } else { rule.printer.clone() };
            printers.push(Entry::new(rule.printer.clone(), shown));
        }
        Row::new().show(ui, |ui, _| {
            let mut paper = rule.paper.clone();
            Select::new(format!("Paper of rule {number}"), Bind::bound(&mut paper), &papers).show(ui);
            if paper != rule.paper {
                change = Some(Change::Paper(i, paper));
            }
            let mut printer = rule.printer.clone();
            Select::new(format!("Printer of rule {number}"), Bind::bound(&mut printer), &printers).placeholder("Choose a printer…").show(ui);
            if printer != rule.printer {
                change = Some(Change::Printer(i, printer));
            }
            if Button::new("Remove").id_salt(("atlas-rule-remove", i)).tooltip(format!("Remove rule {number}")).show(ui).clicked() {
                change = Some(Change::Remove(i));
            }
        });
    }
    Row::new().show(ui, |ui, _| {
        if Button::new("Add rule").show(ui).clicked() {
            change = Some(Change::Add);
        }
        if Button::new("Restore starting rules").show(ui).clicked() {
            change = Some(Change::Restore);
        }
    });
    if let Some(duplicate) = first_duplicate(&editor.rows) {
        Text::new(format!("{duplicate} has more than one rule. The first one is used.")).shade(Shade::Muted).show(ui);
    }
    if let Some(problem) = &editor.problem {
        Text::new(problem.clone()).shade(Shade::Muted).show(ui);
    }
    let Some(change) = change else { return };
    let mut rows = editor.rows.clone();
    match change {
        Change::Paper(i, paper) => {
            if let Some(rule) = rows.get_mut(i) {
                rule.paper = paper;
            }
        }
        Change::Printer(i, printer) => {
            if let Some(rule) = rows.get_mut(i) {
                rule.printer = printer;
            }
        }
        Change::Remove(i) => {
            if i < rows.len() {
                rows.remove(i);
            }
        }
        Change::Add => {
            // A row with no printer isn't a rule yet: it waits on the page, out of the file.
            let paper = PAPERS.iter().map(|(name, _)| *name).find(|name| !rows.iter().any(|rule| rule.paper == *name)).unwrap_or("US Letter");
            rows.push(PrinterRule { paper: paper.to_string(), printer: String::new() });
            editor.rows = rows;
            return;
        }
        Change::Restore => rows = PrinterRules::starter().rules,
    }
    commit(app, rows);
}

/// The first paper with two rules.
fn first_duplicate(rows: &[PrinterRule]) -> Option<&str> {
    rows.iter().enumerate().find(|(i, rule)| rows.iter().take(*i).any(|earlier| earlier.paper == rule.paper)).map(|(_, rule)| rule.paper.as_str())
}

/// The printers to offer: Print may not have opened yet in this session.
fn list_printers_once(app: &mut PdfCraftApp) {
    if std::mem::replace(&mut app.atlas.print.asked_printers, true) || !app.print_tasks.listed.is_empty() {
        return;
    }
    app.refresh_printers_for_rules();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(paper: &str, printer: &str) -> PrinterRule {
        PrinterRule { paper: paper.into(), printer: printer.into() }
    }

    #[test]
    fn a_row_without_a_printer_stays_out_of_the_rules() {
        let mut source = RulesSource::Fixed(PrinterRules::default());
        save(&mut source, &[rule("A4", "P"), rule("A3", "")]).unwrap();
        let RulesSource::Fixed(saved) = source else { panic!("the same source") };
        assert_eq!(saved.rules, [rule("A4", "P")]);
    }

    #[test]
    fn a_second_rule_for_a_paper_is_pointed_out() {
        assert_eq!(first_duplicate(&[rule("A4", "P"), rule("A3", "Q"), rule("A4", "R")]), Some("A4"));
        assert_eq!(first_duplicate(&[rule("A4", "P"), rule("A3", "P")]), None);
        assert_eq!(first_duplicate(&[]), None);
    }
}
