//! The Layers panel for construction drawings: layers grouped by trade (from their NCS names) or
//! by the drawing they came from, same-named layers merged into one row, a search box, "Only"
//! to isolate a group, and "Electrical focus" to drop the architectural, structural, mechanical
//! and plumbing backgrounds in one click. Sheet containers from combined files ("Page 1", …)
//! stay on through every preset.
//!
//! It replaces the body of PdfCraft's Layers panel (`panels/layers.rs`). Like that panel, it
//! changes what the viewer shows, not the document: a click is no edit and no undo step. It
//! applies each pass's changes in one batch, one re-render. Unlike it, it lists every layer, so it
//! shows neither the `/Order` tree's labels nor leaves out the groups `/Order` omits.

use std::borrow::Cow;

use craft::behavior::{ColumnKey, ColumnWidth, DisplayOrder, IconId, ItemSource};
use craft::ui::buttons::Button;
use craft::ui::choice::{Radio, RadioGroup};
use craft::ui::contract::{
    ActivateOn, Bind, CollectionEvent, ColumnSpec, Props as _, SelectMode, Show as _, ShowCollection as _, ShowContainer as _, ToggleColumn,
};
use craft::ui::display::{Divider, Shade, Text};
use craft::ui::layout_components::Row;
use craft::ui::list::{List, ListRow, OpenSet, RowEvent, RowInk, ToggleCell, ToggleState, TrailingFace, TrailingPart};
use craft::ui::runtime::env::Label;
use craft::ui::text::TextField;
use pdfcraft_atlas::layers::{LayerAction, LayerGroup, LayerId, LayerInput, LayerModel, Visibility};
use pdfcraft_engine::DocId;
use pdfcraft_render::LayerOp;

use crate::PdfCraftApp;

/// The eye column.
const EYE: ColumnKey = ColumnKey::new("eye");
/// The label column.
const NAME: ColumnKey = ColumnKey::new("name");
/// A group row's "Only" button.
const ONLY: TrailingPart = TrailingPart::new(0);

/// How the panel groups the layers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Grouping {
    /// By trade, from the NCS designator or the name's words.
    #[default]
    Trade,
    /// By the drawing (xref) a layer came from.
    Drawing,
}

/// One document's search text, grouping and open groups.
#[derive(Default)]
pub(crate) struct ViewState {
    query: String,
    grouping: Grouping,
    /// The open trade groups, by title.
    open_trade: OpenSet<String>,
    /// The open drawing groups, by title.
    open_drawing: OpenSet<String>,
    /// The first trade group has been opened: the trade Atlas quotes from starts open, the rest closed.
    seeded: bool,
}

impl ViewState {
    fn open(&self) -> &OpenSet<String> {
        match self.grouping {
            Grouping::Trade => &self.open_trade,
            Grouping::Drawing => &self.open_drawing,
        }
    }

    fn open_mut(&mut self) -> &mut OpenSet<String> {
        match self.grouping {
            Grouping::Trade => &mut self.open_trade,
            Grouping::Drawing => &mut self.open_drawing,
        }
    }
}

/// A row of the list: a group (its index in the grouping) or a merged layer (its index in
/// [`LayerModel::layers`]). A grouping lists each layer under one group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    Group(usize),
    Layer(usize),
}

/// A row as the list shows it.
struct Entry {
    key: Key,
    depth: usize,
    /// `Some(open)` for a group.
    group: Option<bool>,
    label: String,
    visibility: Visibility,
}

/// The rows the list shows, in order.
struct Rows {
    entries: Vec<Entry>,
}

impl Rows {
    /// Every group, with the layers of the open ones under it.
    fn grouped(model: &LayerModel, groups: &[LayerGroup], open: &OpenSet<String>) -> Self {
        let mut entries = Vec::new();
        for (g, group) in groups.iter().enumerate() {
            let is_open = open.is_open(&group.title);
            let visibility = model.visibility_of(&group.layers);
            entries.push(Entry { key: Key::Group(g), depth: 0, group: Some(is_open), label: group.title.clone(), visibility });
            if is_open {
                entries.extend(group.layers.iter().filter_map(|&i| layer_entry(model, i, 1)));
            }
        }
        Rows { entries }
    }

    /// The search results, on their own.
    fn found(model: &LayerModel, hits: &[usize]) -> Self {
        Rows { entries: hits.iter().filter_map(|&i| layer_entry(model, i, 0)).collect() }
    }

    fn at(&self, at: usize) -> Option<&Entry> {
        self.entries.get(at)
    }
}

fn layer_entry(model: &LayerModel, i: usize, depth: usize) -> Option<Entry> {
    let layer = model.layers.get(i)?;
    Some(Entry { key: Key::Layer(i), depth, group: None, label: layer.parsed.base.clone(), visibility: layer.visibility() })
}

impl DisplayOrder<Key> for Rows {
    fn len(&self) -> usize {
        self.entries.len()
    }

    fn key(&self, at: usize) -> Key {
        self.at(at).map_or(Key::Group(usize::MAX), |e| e.key)
    }

    fn index_of(&self, key: &Key) -> Option<usize> {
        self.entries.iter().position(|e| e.key == *key)
    }

    fn depth(&self, at: usize) -> usize {
        self.at(at).map_or(0, |e| e.depth)
    }

    fn has_children(&self, at: usize) -> bool {
        self.at(at).is_some_and(|e| e.group.is_some())
    }

    fn open(&self, at: usize) -> bool {
        self.at(at).and_then(|e| e.group).unwrap_or(false)
    }

    fn text(&self, at: usize) -> Option<Cow<'_, str>> {
        self.at(at).map(|e| Cow::Borrowed(e.label.as_str()))
    }
}

impl ItemSource<Key> for Rows {
    /// A mixed eye reads as off, so a press or Space turns the whole row on.
    fn toggled(&self, at: usize, column: &ColumnKey) -> bool {
        *column == EYE && self.at(at).is_some_and(|e| e.visibility == Visibility::On)
    }
}

/// [`LayerAction`] with owned layer lists, so it can outlive the pass's borrows.
enum Owned {
    Set(Vec<usize>, bool),
    Isolate(Vec<usize>),
    ElectricalFocus,
    ShowAll,
}

impl Owned {
    fn borrowed(&self) -> LayerAction<'_> {
        match self {
            Owned::Set(layers, visible) => LayerAction::Set { layers, visible: *visible },
            Owned::Isolate(layers) => LayerAction::Isolate { layers },
            Owned::ElectricalFocus => LayerAction::ElectricalFocus,
            Owned::ShowAll => LayerAction::ShowAll,
        }
    }
}

/// Draw the Layers panel's body for the active document and apply what the user changed. Returns
/// `true`: the panel is drawn, and PdfCraft's own body is not.
pub(crate) fn show(app: &mut PdfCraftApp, ui: &mut egui::Ui) -> bool {
    let Some((index, id)) = app.active_ids() else { return true };
    let Some(doc) = app.session.get(id) else { return true };
    let info = &doc.info;
    if info.layers.is_empty() {
        crate::panels::empty_state(ui, "layers", "This document has no layers.");
        return true;
    }
    let input: Vec<LayerInput<'_>> = info.layers.iter().map(|l| LayerInput { id: l.id, name: &l.name, visible: l.visible }).collect();
    let model = LayerModel::new(&input);
    let state = app.atlas.layers.entry(id).or_default();
    let actions = body(ui, &model, info.layers.len(), state);
    let changes: Vec<(LayerId, bool)> = actions.iter().flat_map(|a| model.changes(a.borrowed())).collect();
    apply(app, index, id, &changes);
    true
}

/// The panel's controls and list; what the user asked for, in order.
fn body(ui: &mut egui::Ui, model: &LayerModel, groups_in_file: usize, state: &mut ViewState) -> Vec<Owned> {
    let mut actions = Vec::new();
    if !state.seeded {
        if let Some(first) = model.by_discipline().first() {
            state.open_trade.set(&first.title, true);
        }
        state.seeded = true;
    }

    TextField::search("Search layers", Bind::bound(&mut state.query)).placeholder("Search layers").show(ui);
    Row::new().show(ui, |ui, _| {
        let focus = Button::new("Electrical focus").tooltip("Hide architectural, structural, civil, mechanical and plumbing layers");
        if focus.show(ui).clicked() {
            actions.push(Owned::ElectricalFocus);
        }
        if Button::new("Show all").tooltip("Show every layer").show(ui).clicked() {
            actions.push(Owned::ShowAll);
        }
    });
    RadioGroup::new("Group layers", Bind::bound(&mut state.grouping)).show(ui, |ui, _| {
        Radio::new(Grouping::Trade).label("By trade").show(ui);
        Radio::new(Grouping::Drawing).label("By drawing").show(ui);
    });
    let merged = model.layers.len();
    if merged < groups_in_file {
        Text::new(format!("{groups_in_file} layers, {merged} after merging same-named ones")).shade(Shade::Faint).show(ui);
    }
    Divider::horizontal().show(ui);

    let searching = !state.query.trim().is_empty();
    let groups = match state.grouping {
        _ if searching => Vec::new(),
        Grouping::Trade => model.by_discipline(),
        Grouping::Drawing => model.by_source(),
    };
    let rows = if searching {
        let hits = model.search(&state.query);
        Text::new(format!("{} matching", hits.len())).shade(Shade::Muted).show(ui);
        Row::new().show(ui, |ui, _| {
            if Button::new("Only these").tooltip("Show only the matching layers").enabled(!hits.is_empty()).show(ui).clicked() {
                actions.push(Owned::Isolate(hits.clone()));
            }
            if Button::new("Hide these").tooltip("Hide the matching layers").enabled(!hits.is_empty()).show(ui).clicked() {
                actions.push(Owned::Set(hits.clone(), false));
            }
        });
        Rows::found(model, &hits)
    } else {
        Rows::grouped(model, &groups, state.open())
    };

    let columns = vec![
        ColumnSpec::toggle(EYE, Label::Empty, ToggleColumn::sweepable()).icon(IconId::new("eye")),
        ColumnSpec::new(NAME, Label::Empty, ColumnWidth::fill(1.0)),
    ];
    let out = List::<Key>::new("Layers")
        .header(false)
        .tree(true)
        .natural_height(true)
        .select(SelectMode::Single)
        .activate(ActivateOn::Click)
        .columns(columns)
        .show_items(ui, &rows, &mut |key, icx| {
            let Some(entry) = rows.index_of(key).and_then(|at| rows.at(at)) else { return ListRow::new("") };
            let mut eye = ToggleCell::eye(EYE, entry.visibility == Visibility::On).row_press();
            if entry.visibility == Visibility::Mixed {
                eye.state = ToggleState::Mixed;
            }
            let row = ListRow::new(entry.label.clone()).depth(entry.depth).cells(icx.cells()).state(icx.row.clone()).toggle(eye);
            let row = if entry.visibility == Visibility::Off { row.ink(RowInk::Dimmed) } else { row };
            match (entry.key, entry.group) {
                (Key::Group(g), Some(open)) => {
                    let count = groups.get(g).map_or(0, |group| group.layers.len());
                    row.group(open)
                        .strong(true)
                        .trailing_part(ONLY, TrailingFace::Strong("Only".into()), "Only this group")
                        .trailing(count.to_string())
                }
                (Key::Layer(i), _) => match model.layers.get(i) {
                    Some(layer) => {
                        let mut detail = Vec::new();
                        if let Some(xref) = &layer.parsed.xref {
                            detail.push(xref.clone());
                        }
                        if searching {
                            detail.push(layer.parsed.discipline.label().to_owned());
                        }
                        if layer.members.len() > 1 {
                            detail.push(format!("×{}", layer.members.len()));
                        }
                        let row = row.tooltip(layer.name.clone());
                        if detail.is_empty() { row } else { row.optional(detail.join(" · ")) }
                    }
                    None => row,
                },
                _ => row,
            }
        });

    // A press on an eye or on "Only" may also count as a click on its row: the row's own click
    // waits for a pass with neither.
    let mut pressed = false;
    let layers_of = |key: Key| match key {
        Key::Group(g) => groups.get(g).map(|group| group.layers.clone()).unwrap_or_default(),
        Key::Layer(i) => vec![i],
    };
    for event in &out.events {
        match event {
            CollectionEvent::Toggle(edit) => {
                if let Some(cell) = edit.landed() {
                    actions.push(Owned::Set(layers_of(cell.key), cell.on));
                    pressed = true;
                }
            }
            CollectionEvent::Item(Key::Group(g), RowEvent::Trailing { part, .. }) if *part == ONLY => {
                actions.push(Owned::Isolate(layers_of(Key::Group(*g))));
                pressed = true;
            }
            CollectionEvent::Open(change) => {
                if let Key::Group(g) = change.key {
                    let titles: Vec<String> = if change.all {
                        groups.iter().map(|group| group.title.clone()).collect()
                    } else {
                        groups.get(g).map(|group| vec![group.title.clone()]).unwrap_or_default()
                    };
                    for title in &titles {
                        state.open_mut().set(title, change.open);
                    }
                }
            }
            _ => {}
        }
    }
    if !pressed {
        for event in &out.events {
            match event {
                CollectionEvent::Activate(Key::Group(g)) => {
                    if let Some(group) = groups.get(*g) {
                        let open = state.open().is_open(&group.title);
                        state.open_mut().set(&group.title, !open);
                    }
                }
                CollectionEvent::Activate(Key::Layer(i)) => {
                    let on = model.layers.get(*i).is_some_and(|l| l.visibility() == Visibility::On);
                    actions.push(Owned::Set(vec![*i], !on));
                }
                _ => {}
            }
        }
    }
    actions
}

/// Apply the panel's changes to the document's view in one batch (one re-render), as PdfCraft's
/// panel applies its one: the view's layer state changes, the document does not.
fn apply(app: &mut PdfCraftApp, index: usize, id: DocId, changes: &[(LayerId, bool)]) {
    if changes.is_empty() {
        return;
    }
    let ops: Vec<(LayerOp, LayerId)> = changes.iter().map(|(layer, on)| (if *on { LayerOp::On } else { LayerOp::Off }, *layer)).collect();
    if app.session.set_layer_state(id, &ops, false)
        && let Some(view) = app.views.get_mut(index)
    {
        view.invalidate_content();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(names: &[&str]) -> LayerModel {
        let input: Vec<LayerInput<'_>> =
            names.iter().enumerate().map(|(n, name)| LayerInput { id: (u32::try_from(n).unwrap_or(0) + 10, 0), name, visible: true }).collect();
        LayerModel::new(&input)
    }

    fn labels(rows: &Rows) -> Vec<&str> {
        rows.entries.iter().map(|e| e.label.as_str()).collect()
    }

    #[test]
    fn a_closed_group_hides_its_layers_and_an_open_one_lists_them_under_it() {
        let model = model(&["E-POWR", "E-LITE", "A-WALL"]);
        let groups = model.by_discipline();
        let mut open = OpenSet::new();
        let closed = Rows::grouped(&model, &groups, &open);
        assert_eq!(labels(&closed), ["Electrical", "Architectural"]);

        open.set(&"Electrical".to_owned(), true);
        let rows = Rows::grouped(&model, &groups, &open);
        assert_eq!(labels(&rows), ["Electrical", "E-LITE", "E-POWR", "Architectural"]);
        assert!(rows.entries.iter().filter(|e| e.group.is_none()).all(|e| e.depth > 0), "layers sit under their group");
    }

    #[test]
    fn a_group_with_layers_on_and_off_shows_a_mixed_eye_that_turns_it_on() {
        let input = [LayerInput { id: (1, 0), name: "E-POWR", visible: true }, LayerInput { id: (2, 0), name: "E-LITE", visible: false }];
        let model = LayerModel::new(&input);
        let rows = Rows::grouped(&model, &model.by_discipline(), &OpenSet::new());
        assert_eq!(rows.entries.first().map(|e| e.visibility), Some(Visibility::Mixed));
        assert!(!rows.toggled(0, &EYE), "a mixed eye reads off, so the column's flip turns the group on");
    }
}
