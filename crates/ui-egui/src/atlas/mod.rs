//! Atlas fork: what Atlas PDF adds to the window.
//!
//! Everything Atlas adds lives here, reached from a handful of one-line hooks in the upstream
//! files, so the fork merges cleanly. Strings are plain English on purpose: `tl!` literals would
//! have to be added to every upstream translation catalogue.
//!
//! The takeoff comes in through these hooks:
//! - `state.rs`: `QuickTool::Takeoff` and `RightPanel::Takeoff`;
//! - `canvas.rs` and `canvas/page_tools.rs`: the marks the tool picks from, and the tool itself;
//! - `commands/catalog.rs` and `commands.rs`: the Atlas menu's commands, with the 1, 2 and 3 keys;
//! - `menus.rs`: the Atlas menu;
//! - `chrome/mode_bar.rs`: the menu bar's room beside the mode bar, so the extra title folds into "…";
//! - `hotbar.rs`: the three box buttons under the floating toolbar's tools;
//! - `panels/side_panels.rs` and `panels/right.rs`: the Takeoff panel in the dock;
//! - `app/control.rs` and `control/host.rs`: the control channel's names;
//! - `editing.rs`: a new box stays unselected.
//!
//! The Layers panel comes in through `panels/layers.rs`, whose body it replaces (`layers_panel`).
//!
//! The printer rules (`print_routing`, `print_rules_ui`, `printer_papers`) come in through the Print
//! dialog's pass (`workflows/print_ui/dialog.rs`), its rows (`print_ui/body.rs`), its draft
//! (`print_ui/draft.rs`), the print tasks (`workflows/print_ui.rs`), the saved settings
//! (`app/settings.rs`, `app/prefs.rs`) and the Preferences pages (`dialogs/preferences.rs`).
//!
//! Document tabs across several windows (`windows`, with the tear-off in `tear_off`) come in
//! through `lib.rs` (the app's `windows` field and the re-exports), `app.rs` (each window's pass
//! after the main window's, the raw input and control channel in the focused window),
//! `chrome.rs` (each window's shell key), `chrome/doc_tabs.rs` (the strip's tear-off, drops from
//! other windows and the tab menu's window rows), `commands.rs` and `menus.rs` (the Window
//! menu), `editing/close.rs` (quitting and closing a window ask about every window),
//! `app/files.rs` and `app/picks.rs` (a file picked from a window opens there), `app/reload.rs`,
//! `persist/last_session.rs` and `persist/recovery.rs` (every window's documents), `app/prefs.rs`
//! (the reading colours), `notices.rs` (job progress in the main window),
//! `workflows/combine_ui/session.rs` (Combine files in the main window), `dialogs/rename_ui.rs`
//! and `control/host.rs` (the window list).
//!
//! Atlas ▸ Compare drawing sets… (`drawing_compare`) comes in through the Atlas menu's commands
//! and `app.rs` (its pass, once per frame).
//!
//! Page thumbnails dragged from one window's Pages panel into another window's document
//! (`page_drop`) come in through `panels/pages.rs` (the panel's target, and its body for the
//! windows drawn inside the main one, with `panels.rs`) and `canvas.rs` (the page view's target).

pub(crate) mod drawing_compare;
mod layers_panel;
mod menu_room;
pub(crate) mod page_drop;
pub(crate) mod print_routing;
pub(crate) mod print_rules_ui;
pub(crate) mod printer_papers;
mod takeoff_panel;
mod takeoff_tool;
pub(crate) mod tear_off;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod updates;
pub mod windows;

use craft::behavior::IconId;
use craft::keymap::{Key, Mods};
use craft::menu::{Chord, Item, Menu, Node};
use craft::ui::buttons::IconButton;
use craft::ui::canvas::OpacityDigit;
use craft::ui::contract::{Props as _, Show as _};
use craft::ui::display::Divider;
use craft::ui::primitives::IconSpec;
use craft::ui::runtime::commands::{CommandDef, CommandKind, CommandRef, CommandSet as _, CommandState, FirePhase, FireSource, Fired, Scope};
use craft::ui::runtime::env::Env;
use craft::ui::style::DataColor;
use pdfcraft_atlas::takeoff::{Listing, Mark, MarkText, Status};
use pdfcraft_engine::{DocId, Document, Edit};

use crate::{PdfCraftApp, QuickTool, RightPanel};

pub(crate) use layers_panel::show as layers_panel;
pub(crate) use menu_room::menu_room;
pub(crate) use takeoff_panel::show as takeoff_panel;
pub(crate) use takeoff_tool::TakeoffTool;

/// Atlas's per-window state.
#[derive(Default)]
pub(crate) struct AtlasState {
    /// The active document's marks, for its edit generation.
    listing: Option<(DocId, u64, Result<Listing, String>)>,
    /// The Takeoff panel's filters and editor.
    panel: takeoff_panel::PanelState,
    /// The Layers panel's search, grouping and open groups, per document.
    layers: std::collections::HashMap<DocId, layers_panel::ViewState>,
    /// The printer rules the Print dialog follows, and Preferences edits.
    pub(crate) print: print_routing::PrintRulesState,
    /// The update check, and an installed copy's updater.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) updates: updates::UpdateState,
    /// The tab carried in a window of its own while the button is held.
    pub(crate) tear_off: Option<tear_off::TornTab>,
    /// Windows that open maximized, taken from a maximized window.
    pub(crate) maximize: Vec<windows::WindowId>,
    /// Pages let go over another window this frame, copied there once every window has drawn.
    pub(crate) page_drop: Option<page_drop::PageDrop>,
    /// The drawing comparison running in the background.
    pub(crate) compare: Option<drawing_compare::Job>,
    /// Compare drawing sets… was chosen in this window: its dialog opens there in the next pass,
    /// which has the context.
    pub(crate) compare_asked: Option<windows::WindowId>,
    /// The window whose Compare drawing sets dialog is open.
    pub(crate) compare_dialog: Option<windows::WindowId>,
}

impl AtlasState {
    /// The document's takeoff marks, read once per edit generation.
    fn listing(&mut self, id: DocId, doc: &Document) -> Option<&Listing> {
        let generation = doc.edit_generation();
        if self.listing.as_ref().is_none_or(|(d, g, _)| *d != id || *g != generation) {
            self.listing = Some((id, generation, doc.takeoff_marks()));
        }
        self.listing.as_ref().and_then(|(_, _, l)| l.as_ref().ok())
    }
}

/// The marks a takeoff tool picks from on `doc`'s pages: none unless `tool` is a takeoff tool, so
/// no other tool reads them.
pub(crate) fn tool_marks<'a>(state: &'a mut AtlasState, id: DocId, doc: &Document, tool: QuickTool) -> &'a [Mark] {
    if !matches!(tool, QuickTool::Takeoff(_)) {
        return &[];
    }
    state.listing(id, doc).map(|l| l.marks.as_slice()).unwrap_or_default()
}

/// The control channel's name for a takeoff tool.
pub(crate) fn tool_name(status: Status) -> String {
    format!("takeoff-{}", status.pdf_name().to_ascii_lowercase())
}

/// The takeoff tool a control-channel name picks (`takeoff-included`, …).
pub(crate) fn tool_from_name(name: &str) -> Option<QuickTool> {
    Status::ALL.into_iter().find(|s| tool_name(*s) == name).map(QuickTool::Takeoff)
}

fn digit(status: Status) -> Key {
    match status {
        Status::Included => Key::Num1,
        Status::IncludedWithComments => Key::Num2,
        Status::Excluded => Key::Num3,
    }
}

/// Pick a takeoff tool and show the Takeoff panel beside the drawing.
fn pick_tool(app: &mut PdfCraftApp, status: Status) {
    app.quick_tool = QuickTool::Takeoff(status);
    open_panel(app);
}

/// Show the Takeoff panel in the side panel's place, as the rail's Takeoff button does.
fn open_panel(app: &mut PdfCraftApp) {
    if app.right() != Some(RightPanel::Takeoff) {
        app.choose_right_panel(Some(RightPanel::Takeoff));
    }
}

/// The edit that gives the active document's selected takeoff mark `status`, keeping its label
/// and comment. `None` when no takeoff mark is selected or it has that status already.
fn restatus_selected(app: &mut PdfCraftApp, status: Status) -> Option<Edit> {
    let (index, id) = app.active_ids()?;
    let (page, annotation) = app.views.get(index)?.session.comments.primary()?;
    let doc = app.session.get(id)?;
    let mark = app.atlas.listing(id, doc)?.marks.iter().find(|m| m.page == page && m.index == annotation)?;
    if mark.status == status {
        return None;
    }
    let text = MarkText { status, label: mark.label.clone(), comment: mark.comment.clone() };
    Some(Edit::UpdateTakeoffMark { page, index: annotation, text })
}

/// The Atlas menu's commands: a takeoff tool, the Takeoff panel and the CSV export.
const PANEL_COMMAND: &str = "atlas.takeoff_panel";
const EXPORT_COMMAND: &str = "atlas.export_csv";
const COMPARE_COMMAND: &str = "atlas.compare_drawings";

fn tool_command(status: Status) -> &'static str {
    match status {
        Status::Included => "atlas.takeoff.included",
        Status::IncludedWithComments => "atlas.takeoff.included_with_comments",
        Status::Excluded => "atlas.takeoff.excluded",
    }
}

fn tool_of_command(id: &str) -> Option<Status> {
    Status::ALL.into_iter().find(|s| tool_command(*s) == id)
}

/// Whether `id` is one of the Atlas menu's commands.
pub(crate) fn is_menu_command(id: &str) -> bool {
    id == PANEL_COMMAND || id == EXPORT_COMMAND || id == COMPARE_COMMAND || tool_of_command(id).is_some()
}

/// The Atlas commands for the catalog, each with its default chords: the takeoff tools take the
/// bare digits 1, 2 and 3, as V and H take theirs. A bare digit is never a native menu's key
/// equivalent, so a text field keeps it, and the runtime fires it only while nothing types.
pub(crate) fn command_defs() -> Vec<(CommandDef, Vec<Chord>)> {
    let mut defs: Vec<(CommandDef, Vec<Chord>)> = Status::ALL
        .into_iter()
        .map(|status| {
            let def = CommandDef::new(CommandRef::new(tool_command(status)), status.label(), Scope::app())
                .with_icon("square")
                .with_kind(CommandKind::Radio { group: Some("takeoff".into()) });
            (def, vec![Chord::new(Mods::default(), digit(status))])
        })
        .collect();
    defs.push((CommandDef::new(CommandRef::new(PANEL_COMMAND), "Takeoff panel", Scope::app()).with_icon("list-checks"), Vec::new()));
    defs.push((CommandDef::new(CommandRef::new(EXPORT_COMMAND), "Export takeoff as CSV…", Scope::app()).with_icon("file-output"), Vec::new()));
    defs.push((CommandDef::new(CommandRef::new(COMPARE_COMMAND), "Compare drawing sets…", Scope::app()).with_icon("git-compare"), Vec::new()));
    defs
}

/// The framework's canvas opacity key (`OpacityDigit`) that also takes a takeoff tool's digit. The
/// framework registers those keys for every app, and the first of two commands bound to one key
/// wins, so the takeoff keys would never fire while it is enabled.
fn opacity_digit(status: Status) -> OpacityDigit {
    match status {
        Status::Included => OpacityDigit::OpacityOne,
        Status::IncludedWithComments => OpacityDigit::OpacityTwo,
        Status::Excluded => OpacityDigit::OpacityThree,
    }
}

/// The Atlas commands, and the opacity keys they turn off, for their state rows.
pub(crate) fn commands() -> impl Iterator<Item = CommandRef> {
    let opacity = Status::ALL.into_iter().map(|s| opacity_digit(s).id());
    Status::ALL.into_iter().map(tool_command).chain([PANEL_COMMAND, EXPORT_COMMAND, COMPARE_COMMAND]).chain(opacity).map(CommandRef::new)
}

/// An Atlas command's state, or `None` for another command. The opacity keys the takeoff tools
/// share are always off: no PdfCraft tool has an opacity to set, and a key whose first command is
/// off goes on to the next command bound to it.
pub(crate) fn command_state(app: &PdfCraftApp, command: &CommandRef) -> Option<CommandState> {
    let id = command.id.as_str();
    if Status::ALL.into_iter().any(|s| opacity_digit(s).id() == id) {
        return Some(CommandState::new().enabled(false));
    }
    if !is_menu_command(id) {
        return None;
    }
    let has_doc = app.active_ids().is_some();
    if id == COMPARE_COMMAND {
        return Some(CommandState::new().enabled(drawing_compare::can_start(app)).hint_alone(true));
    }
    let state = CommandState::new().enabled(id == PANEL_COMMAND || has_doc).hint_alone(true);
    Some(match tool_of_command(id) {
        Some(status) => state.checked(app.quick_tool == QuickTool::Takeoff(status)),
        None => state,
    })
}

/// Run an Atlas command; `false` for another command.
///
/// A takeoff tool's key with a takeoff mark selected (by any tool) re-marks it with that status;
/// with none selected, or one that has that status already, it picks the tool. The menu and the
/// palette always pick the tool.
pub(crate) fn run_command(app: &mut PdfCraftApp, fired: &Fired) -> bool {
    let id = fired.command.id.as_str();
    if !is_menu_command(id) {
        return false;
    }
    if fired.phase != FirePhase::Press {
        return true;
    }
    if let Some(status) = tool_of_command(id) {
        let edit = if fired.source == FireSource::Key { restatus_selected(app, status) } else { None };
        match edit {
            Some(edit) => {
                if let Some(view) = app.active.and_then(|i| app.views.get_mut(i)) {
                    view.session.pending_edit = Some(edit);
                }
            }
            None => pick_tool(app, status),
        }
    } else if id == PANEL_COMMAND {
        open_panel(app);
    } else if id == COMPARE_COMMAND {
        app.atlas.compare_asked = Some(app.current_window());
    } else {
        takeoff_panel::export_csv(app);
    }
    true
}

/// The Atlas menu: the takeoff tools, the Takeoff panel and the CSV export, then Compare drawing
/// sets…. The tools' digits
/// show as their shortcuts; a bare digit never becomes a native menu's key equivalent.
pub(crate) fn menu() -> Menu {
    let mut tools: Vec<Node> = Status::ALL
        .into_iter()
        .map(|status| Item::new(tool_command(status), status.label()).shortcut(Chord::new(Mods::default(), digit(status))).radio(false).into())
        .collect();
    tools.push(Node::Separator);
    tools.push(Item::new(PANEL_COMMAND, "Takeoff panel").into());
    tools.push(Item::new(EXPORT_COMMAND, "Export takeoff as CSV…").into());
    Menu::new("Atlas", vec![Node::submenu("Takeoff", tools), Item::new(COMPARE_COMMAND, "Compare drawing sets…").into()])
}

/// The takeoff tools under the floating toolbar's tools: a divider, then a green, a yellow and a
/// red box, each with its key in the corner.
pub(crate) fn quick_bar_tools(ui: &mut egui::Ui, app: &mut PdfCraftApp) {
    Divider::horizontal().show(ui);
    let env = Env::of(ui);
    let [r, g, b, a] = env.tokens.color.text.muted.0;
    let ink = egui::Color32::from_rgba_unmultiplied(r, g, b, a);
    let font = egui::TextStyle::Small.resolve(ui.style());
    for status in Status::ALL {
        let label = status.label();
        let icon = IconSpec::svg(IconId::new("square")).data_color(DataColor::new(takeoff_tool::color(status)));
        let button = IconButton::new(icon)
            .label(label)
            .tooltip(format!("{label} (key {})", status.hotkey()))
            .selected(app.quick_tool == QuickTool::Takeoff(status))
            .show(ui);
        let rect = button.response.rect;
        ui.painter().text(
            rect.right_bottom() - egui::Vec2::splat(env.tokens.space.gap.tight),
            egui::Align2::RIGHT_BOTTOM,
            status.hotkey(),
            font.clone(),
            ink,
        );
        if button.clicked() {
            pick_tool(app, status);
        }
    }
}
