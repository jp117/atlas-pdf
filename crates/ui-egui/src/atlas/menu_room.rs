//! Atlas fork: the width the menu bar gets beside the mode bar.
//!
//! The mode bar's row lays the menu bar out at the width of all its titles and gives the mode bar what is left. The
//! mode bar fills that rest, so the row never learns that the current mode tab and the search need room too: when
//! the titles leave too little, they don't fold into "…" and the mode strip runs under the search. Atlas adds a
//! seventh title, which is enough to cover the current tab at the smallest window. Offering the menu bar only the
//! room the current tab and the search leave makes the bar fold its titles that no longer fit.

use std::borrow::Cow;

use craft::behavior::{DisplayOrder, IconId, ItemSource};
use craft::ui::buttons::IconButton;
use craft::ui::contract::{Gap, Props as _, Show as _, ShowCollection as _, ShowContainer as _};
use craft::ui::layout::measure_slot;
use craft::ui::layout_components::Row;
use craft::ui::runtime::env::Env;
use craft::ui::tabs::{Tab, TabKind, TabStrip};

/// One tab: the current mode, which the strip shows whatever the room.
struct CurrentTab<'a>(&'a str);

impl DisplayOrder<usize> for CurrentTab<'_> {
    fn len(&self) -> usize {
        1
    }

    fn key(&self, at: usize) -> usize {
        at
    }

    fn index_of(&self, key: &usize) -> Option<usize> {
        (*key == 0).then_some(0)
    }

    fn text(&self, at: usize) -> Option<Cow<'_, str>> {
        (at == 0).then_some(Cow::Borrowed(self.0))
    }
}

impl ItemSource<usize> for CurrentTab<'_> {}

/// The width the menu bar may take in `ui`, the row it shares with the mode bar: what is left after the mode bar's
/// padding, the `current` mode's tab, the search button and the gaps between them.
pub(crate) fn menu_room(ui: &mut egui::Ui, current: &'static str) -> f32 {
    let room = ui.available_width();
    let took = measure_slot(ui, room, |ui| {
        Row::new().gap(Gap::None).show(ui, |ui, _| {
            let strip = TabStrip::new(current).kind(TabKind::Text).natural_height(true).shown(0);
            let _ = strip.show_items(ui, &CurrentTab(current), &mut |_, _| Tab::new(current).text_role(craft::theme::TypeRole::Label));
            IconButton::new(IconId::new("search")).label("Search").show(ui);
        });
    });
    let tokens = &Env::of(ui).tokens;
    // The mode bar pads both ends by the control pad and keeps its end region a stack gap from its body; the row puts
    // a row gap between the menus and the mode bar.
    let spacing = 2.0 * tokens.space.pad.control + tokens.space.gap.stack + tokens.space.gap.row;
    (room - took.x - spacing).max(0.0)
}
