//! The Takeoff panel: the three tools with their counts, every mark sheet by sheet, the selected
//! mark's status and label, and CSV export. Comments go on the quote, not on boxes, so the panel
//! has none (a comment another program left on a box is kept when the box is edited).
//!
//! The dock draws the panel's title and Close button; this is its body.

use craft::behavior::IconId;
use craft::host::{PickRequest, Picked, WriteIntent};
use craft::theme::{TypeRole, Variant};
use craft::ui::buttons::Button;
use craft::ui::choice::{Checkbox, Radio, RadioGroup};
use craft::ui::contract::{Bind, Props as _, Scroll, Show as _, ShowContainer as _};
use craft::ui::display::{Divider, Shade, Text};
use craft::ui::layout_components::Stack;
use craft::ui::primitives::{HAlign, IconSpec};
use craft::ui::style::DataColor;
use craft::ui::text::TextField;
use pdfcraft_atlas::takeoff::{self, Listing, MAX_TEXT, Mark, MarkText, Status};
use pdfcraft_engine::{DocId, Edit};

use super::takeoff_tool::color;
use crate::{PdfCraftApp, QuickTool};

/// What the panel shows, and the selected mark's editable copy.
#[derive(Default)]
pub(crate) struct PanelState {
    /// Statuses filtered out of the list, in [`Status::ALL`] order.
    hidden: [bool; 3],
    /// Only the current page's marks.
    this_page: bool,
    editor: Option<Editor>,
}

struct Editor {
    doc: DocId,
    page: usize,
    index: usize,
    status: Status,
    label: String,
    comment: String,
    /// The mark as it was when the editor was filled: a change made elsewhere (a 1/2/3 key, an
    /// undo) refills it.
    original: MarkText,
}

fn slot(status: Status) -> usize {
    match status {
        Status::Included => 0,
        Status::IncludedWithComments => 1,
        Status::Excluded => 2,
    }
}

/// A square in the status's colour, the icon of its tool and of its marks' rows.
fn swatch(status: Status) -> IconSpec<'static> {
    IconSpec::svg(IconId::new("square")).data_color(DataColor::new(color(status)))
}

/// What a click in the panel asks for, applied once drawing is done.
enum Action {
    Tool(Status),
    Select(usize, usize),
    Edit(Box<Edit>),
    Export,
}

/// The Takeoff panel's body. Its edit is returned, for the side panel's post-pass to apply as it
/// applies every panel's.
pub(crate) fn show(app: &mut PdfCraftApp, ui: &mut egui::Ui) -> Option<Edit> {
    let mut action = None;
    Stack::new().fill().scroll(Scroll::vertical()).show(ui, |ui, _| action = body(app, ui));
    match action? {
        Action::Edit(edit) => return Some(*edit),
        Action::Tool(status) => super::pick_tool(app, status),
        Action::Select(page, annotation) => {
            app.quick_tool = QuickTool::Select;
            if let Some(view) = app.active.and_then(|i| app.views.get_mut(i)) {
                view.go_to_page(page);
                view.session.comments.select_only((page, annotation));
            }
        }
        Action::Export => export_csv(app),
    }
    None
}

fn body(app: &mut PdfCraftApp, ui: &mut egui::Ui) -> Option<Action> {
    let Some((index, id)) = app.active_ids() else {
        Text::new("Open a drawing to start a takeoff.").show(ui);
        return None;
    };
    let doc = app.session.get(id)?;
    let listing: Listing = app.atlas.listing(id, doc).cloned().unwrap_or_default();
    let labels: Vec<String> = doc.info.pages.iter().map(|p| p.label.clone()).collect();
    let can_edit = doc.allows_annotation();
    let view = app.views.get(index)?;
    let (current, selected) = (view.current(), view.session.comments.primary());
    let tool = app.quick_tool;
    let state = &mut app.atlas.panel;
    let mut action = None;

    // The tools, with how many of each this drawing has.
    let counts = listing.counts();
    for status in Status::ALL {
        let n = counts.get(slot(status)).copied().unwrap_or(0);
        let button = Button::new(format!("{}  {n}", status.label()))
            .icon(swatch(status))
            .align(HAlign::Start)
            .selected(tool == QuickTool::Takeoff(status))
            .enabled(can_edit)
            .tooltip(format!("Draw {} boxes (key {})", status.label(), status.hotkey()));
        if button.show(ui).clicked() {
            action = Some(Action::Tool(status));
        }
    }
    if !can_edit {
        Text::new("This document's security settings don't allow comments.").shade(Shade::Muted).show(ui);
    }
    Text::new(
        "Drag a box over equipment; click a box to select it. 1, 2, 3 re-mark the selected box (or pick the tool when none is selected); Delete removes it.",
    )
    .shade(Shade::Faint)
    .show(ui);
    if listing.truncated {
        Text::new("This document has too many annotations; only the first are listed.").shade(Shade::Muted).show(ui);
    }
    Divider::horizontal().show(ui);

    // Filters.
    for status in Status::ALL {
        if let Some(hidden) = state.hidden.get_mut(slot(status)) {
            let mut shown = !*hidden;
            Checkbox::new(Bind::bound(&mut shown)).label(format!("Show {}", status.label())).show(ui);
            *hidden = !shown;
        }
    }
    Checkbox::new(Bind::bound(&mut state.this_page)).label("This page only").show(ui);

    // The marks, sheet by sheet.
    let shown: Vec<&Mark> = listing
        .marks
        .iter()
        .filter(|m| !state.hidden.get(slot(m.status)).copied().unwrap_or(false))
        .filter(|m| !state.this_page || m.page == current)
        .collect();
    if listing.marks.is_empty() {
        Text::new("No takeoff marks yet.").shade(Shade::Muted).show(ui);
    } else if shown.is_empty() {
        Text::new("No marks match the filters.").shade(Shade::Muted).show(ui);
    }
    let mut last_page = None;
    for m in &shown {
        if last_page != Some(m.page) {
            last_page = Some(m.page);
            Text::new(sheet_title(&labels, m.page)).role(TypeRole::BodyStrong).show(ui);
        }
        let label = if m.label.is_empty() { "(no label)".to_owned() } else { m.label.clone() };
        let row = Button::new(label)
            .icon(swatch(m.status))
            .align(HAlign::Start)
            .variant(Variant::GHOST)
            .selected(selected == Some((m.page, m.index)))
            .tooltip(m.status.label());
        if row.show(ui).clicked() {
            action = Some(Action::Select(m.page, m.index));
        }
    }

    // The selected mark.
    let mark = selected.and_then(|(page, index)| listing.marks.iter().find(|m| m.page == page && m.index == index));
    match mark {
        None => state.editor = None,
        Some(m) => {
            let now = MarkText { status: m.status, label: m.label.clone(), comment: m.comment.clone() };
            let fresh = state.editor.as_ref().is_none_or(|e| e.doc != id || e.page != m.page || e.index != m.index || e.original != now);
            if fresh {
                state.editor = Some(Editor {
                    doc: id,
                    page: m.page,
                    index: m.index,
                    status: m.status,
                    label: m.label.clone(),
                    comment: m.comment.clone(),
                    original: now,
                });
            }
        }
    }
    if let Some(e) = state.editor.as_mut() {
        Divider::horizontal().show(ui);
        Text::new("Selected mark").role(TypeRole::BodyStrong).show(ui);
        RadioGroup::new("Status", Bind::bound(&mut e.status)).show(ui, |ui, _| {
            for status in Status::ALL {
                Radio::new(status).label(status.label()).enabled(can_edit).show(ui);
            }
        });
        TextField::new("Label", Bind::bound(&mut e.label)).limit(MAX_TEXT).enabled(can_edit).show(ui);
        let text = MarkText { status: e.status, label: e.label.clone(), comment: e.comment.clone() };
        if Button::new("Save").enabled(can_edit).show(ui).clicked() {
            action = Some(Action::Edit(Box::new(Edit::UpdateTakeoffMark { page: e.page, index: e.index, text })));
        }
        if Button::new("Delete").enabled(can_edit).show(ui).clicked() {
            action = Some(Action::Edit(Box::new(Edit::DeleteAnnotation { page: e.page, index: e.index })));
        }
    }

    Divider::horizontal().show(ui);
    if Button::new("Export takeoff as CSV…").enabled(!listing.marks.is_empty()).show(ui).clicked() {
        action = Some(Action::Export);
    }
    action
}

/// "E-600 · page 3", or "Page 3" for a page without a label.
fn sheet_title(labels: &[String], page: usize) -> String {
    let number = page.saturating_add(1);
    match labels.get(page).map(|l| l.trim()).filter(|l| !l.is_empty() && *l != number.to_string()) {
        Some(label) => format!("{label} · page {number}"),
        None => format!("Page {number}"),
    }
}

/// Save the active document's marks as CSV (asking where; a browser downloads it).
pub(crate) fn export_csv(app: &mut PdfCraftApp) {
    let Some((_, id)) = app.active_ids() else { return };
    let Some(doc) = app.session.get(id) else { return };
    let labels: Vec<String> = doc.info.pages.iter().map(|p| p.label.clone()).collect();
    let name = format!("{} takeoff.csv", doc.name.trim_end_matches(".pdf").trim_end_matches(".PDF"));
    let csv = match doc.takeoff_marks() {
        Ok(listing) => takeoff::to_csv(&listing.marks, &|page| labels.get(page).cloned().unwrap_or_default()),
        Err(e) => {
            app.notify(e);
            return;
        }
    };
    let request = PickRequest::save("takeoff").file_name(name).filter("CSV", &["csv"]);
    app.pick_file(request, None, move |app: &mut PdfCraftApp, _: &egui::Context, picked: Picked| {
        let Some(path) = picked.first_path() else { return };
        // A browser answers with a name, not a path to write: the files service hands the bytes over as a download.
        let written = match picked {
            Picked::Paths(_) => craft::atomic::atomic_write(&path, csv.as_bytes()).map(|()| "Saved the takeoff.").map_err(|e| e.to_string()),
            _ => app.host.files().write(&path, csv.as_bytes(), WriteIntent::SaveAs).map(|_| "Downloaded the takeoff.").map_err(|e| e.to_string()),
        };
        match written {
            Ok(done) => app.notify(done),
            Err(e) => app.notify(e),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_titles_use_real_labels_only() {
        let labels = vec!["E-600".to_owned(), "2".to_owned(), "  ".to_owned()];
        assert_eq!(sheet_title(&labels, 0), "E-600 · page 1");
        // A label that is just the page number says nothing new.
        assert_eq!(sheet_title(&labels, 1), "Page 2");
        assert_eq!(sheet_title(&labels, 2), "Page 3");
        assert_eq!(sheet_title(&labels, 9), "Page 10");
    }
}
