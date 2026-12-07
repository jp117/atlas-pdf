//! The takeoff tools: drag a box over equipment to mark it Included (green), Included w/ comments
//! (yellow) or Excluded (red). The box is labelled with the text inside it (SHX text included), so
//! "LP-1" or "1600A D.S.#1" comes along for free. Comments belong to the quote, not to boxes, so
//! every box is drawn in one drag, yellow included. Clicking a box (without dragging) selects it,
//! for Delete or a 1/2/3 re-mark.
//!
//! The tool is a page tool like Snapshot's: built each pass over the page session, with its drag in
//! the session's `box_drag`, and its new box left in the session's `pending_edit`.

use std::collections::HashMap;
use std::sync::Arc;

use craft::behavior::{CancelReason, Cursor, CursorIcon};
use craft::pages::ui::PlacedPage;
use craft::ui::canvas::{CanvasTool, ToolAccess, ToolAction, ToolContext, ToolPath, ToolPointer};
use craft::ui::primitives::{Draw, PaintShape, StrokeWidth};
use craft::ui::style::DataColor;
use egui::{Color32, CornerRadius, Pos2, Rect};
use pdfcraft_atlas::takeoff::{Mark, NewMark, Status};
use pdfcraft_engine::Edit;
use pdfcraft_render::{DocInfo, PageText};

use crate::canvas::page_box_drag::page_under;
use crate::canvas::page_tools::PageToolCx;
use crate::canvas::{PageBoxDrag, PageSession, PageXform};
use crate::comments::CommentView;

/// The smallest box, in screen points, that counts as a drag rather than a stray click.
const MIN_BOX_PX: f32 = 6.0;
/// The longest automatic label, in characters.
const MAX_LABEL_CHARS: usize = 120;

/// A status's colour, opaque, as the boxes on the page and the toolbar buttons show it.
pub(crate) fn color(status: Status) -> Color32 {
    let c = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let [r, g, b] = status.color();
    Color32::from_rgb(c(r), c(g), c(b))
}

/// The takeoff tool of one pass, over the page session's drag, page text, comment selection and
/// pending edit.
pub(crate) struct TakeoffTool<'a> {
    status: Status,
    /// The document allows comments: without that, no press is the tool's.
    allowed: bool,
    placed: &'a [PlacedPage],
    sizes: &'a [(f32, f32)],
    rotation: u16,
    info: &'a DocInfo,
    /// The document's takeoff marks, for a click to pick from.
    marks: &'a [Mark],
    author: &'a str,
    texts: &'a HashMap<usize, Arc<PageText>>,
    drag: &'a mut PageBoxDrag,
    comments: &'a mut CommentView,
    edit: &'a mut Option<Edit>,
}

impl<'a> TakeoffTool<'a> {
    /// The tool drawing `status` boxes this pass.
    pub(crate) fn new(status: Status, cx: &PageToolCx<'a>, session: &'a mut PageSession) -> Self {
        let PageSession { box_drag, texts, comments, pending_edit, .. } = session;
        TakeoffTool {
            status,
            allowed: cx.allowed,
            placed: cx.pages,
            sizes: cx.sizes,
            rotation: cx.rotation,
            info: cx.info,
            marks: cx.takeoff,
            author: cx.author,
            texts,
            drag: box_drag,
            comments,
            edit: pending_edit,
        }
    }

    fn xform(&self, placed: &PlacedPage) -> PageXform {
        PageXform::of(placed, self.rotation, self.sizes.get(placed.page).copied().unwrap_or_default())
    }

    /// The page under `at` and the user-space point there.
    fn user_point(&self, at: Pos2) -> Option<(usize, [f64; 2])> {
        let placed = page_under(self.placed, at)?;
        let (vx, vy) = self.xform(placed).screen_to_view(at);
        let [x, y] = self.info.pages.get(placed.page)?.view_to_user(vx, vy);
        Some((placed.page, [f64::from(x), f64::from(y)]))
    }

    /// The takeoff mark under `at`, as (page, `/Annots` index).
    fn mark_under(&self, at: Pos2) -> Option<(usize, usize)> {
        let (page, [x, y]) = self.user_point(at)?;
        mark_at(self.marks, page, x, y).map(|index| (page, index))
    }

    /// The new mark for the box `rect` (screen points) on `placed`.
    fn new_mark(&self, placed: &PlacedPage, rect: Rect) -> Option<NewMark> {
        let xf = self.xform(placed);
        let (a, b) = (xf.screen_to_view(rect.left_top()), xf.screen_to_view(rect.right_bottom()));
        let boxed = [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)];
        let info = self.info.pages.get(placed.page)?;
        let (a, b) = (info.view_to_user(boxed[0], boxed[1]), info.view_to_user(boxed[2], boxed[3]));
        let rect = [f64::from(a[0].min(b[0])), f64::from(a[1].min(b[1])), f64::from(a[0].max(b[0])), f64::from(a[1].max(b[1]))];
        let label = self.texts.get(&placed.page).map(|text| label_inside(text, boxed)).unwrap_or_default();
        Some(NewMark { page: placed.page, rect, status: self.status, label, comment: String::new(), author: self.author.to_owned() })
    }
}

impl CanvasTool for TakeoffTool<'_> {
    fn press(&mut self, pointer: &ToolPointer, _cx: &mut ToolContext<'_>) -> ToolAction {
        if !self.allowed {
            return ToolAction::Ignored;
        }
        match page_under(self.placed, pointer.pos) {
            Some(placed) if self.drag.press(placed, pointer.pos) => ToolAction::Claimed,
            _ => ToolAction::Ignored,
        }
    }

    fn drag(&mut self, pointer: &ToolPointer, _cx: &mut ToolContext<'_>) {
        self.drag.drag(pointer.pos);
    }

    fn release(&mut self, pointer: &ToolPointer, _cx: &mut ToolContext<'_>) {
        self.drag.drag(pointer.pos);
        let Some((bounds, dragged)) = self.drag.current() else { return };
        let Some(placed) = self.placed.iter().find(|p| p.rect == bounds) else {
            self.drag.cancel();
            return;
        };
        match self.drag.release(MIN_BOX_PX) {
            Some((_, rect)) => {
                if let Some(mark) = self.new_mark(placed, rect) {
                    *self.edit = Some(Edit::AddTakeoffMark(mark));
                }
            }
            // A click, not a thin drag: it selects the box under it, or nothing.
            None if dragged.width() < MIN_BOX_PX && dragged.height() < MIN_BOX_PX => {
                let hit = self.mark_under(pointer.pos);
                self.comments.select(hit);
            }
            None => {}
        }
    }

    fn cancel(&mut self, _reason: CancelReason, _cx: &mut ToolContext<'_>) {
        self.drag.cancel();
    }

    fn paint(&self, draw: &Draw<'_>, _cx: &ToolContext<'_>) {
        let Some((_, rect)) = self.drag.current() else { return };
        let shape = PaintShape::Rect(rect, CornerRadius::ZERO);
        draw.data_fill(&shape, DataColor::new(color(self.status).gamma_multiply(0.12)));
        draw.stroke(&shape, StrokeWidth::Medium, DataColor::new(color(self.status)));
    }

    fn cursor(&self, cx: &ToolContext<'_>) -> Cursor {
        let Some(at) = cx.pointer.map(|p| p.pos).filter(|at| page_under(self.placed, *at).is_some()) else {
            return Cursor::System(CursorIcon::Default);
        };
        let icon = if !self.allowed {
            CursorIcon::NotAllowed
        } else if !self.drag.is_active() && self.mark_under(at).is_some() {
            CursorIcon::PointingHand
        } else {
            CursorIcon::Crosshair
        };
        Cursor::System(icon)
    }

    fn access(&self, _cx: &ToolContext<'_>) -> Option<ToolAccess> {
        let (_, rect) = self.drag.current()?;
        let name = format!("{} box", self.status.label());
        Some(ToolAccess::new(name).value(format!("{:.0} x {:.0} px", rect.width(), rect.height())))
    }

    fn command_form(&self) -> ToolPath {
        ToolPath::Command("the takeoff_add automation tool")
    }
}

/// The `/Annots` index of the takeoff mark on `page` under the user-space point (x, y): the
/// smallest one containing it, so a box drawn inside a bigger box can still be picked.
fn mark_at(marks: &[Mark], page: usize, x: f64, y: f64) -> Option<usize> {
    let area = |m: &Mark| (m.rect[2] - m.rect[0]) * (m.rect[3] - m.rect[1]);
    marks
        .iter()
        .filter(|m| m.page == page && m.rect[0] <= x && x <= m.rect[2] && m.rect[1] <= y && y <= m.rect[3])
        .min_by(|a, b| area(a).total_cmp(&area(b)))
        .map(|m| m.index)
}

/// The text inside `rect` (view space) on one line, for a mark's label.
fn label_inside(text: &PageText, rect: [f32; 4]) -> String {
    let raw = text.column_text(&text.glyphs_in(rect));
    let mut label = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some((cut, _)) = label.char_indices().nth(MAX_LABEL_CHARS) {
        label.truncate(cut);
    }
    label
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdfcraft_render::text::TextGlyph;

    fn glyph(c: char, x: f32) -> TextGlyph {
        let rect = [x, 10.0, x + 5.0, 20.0];
        TextGlyph { text: c.to_string(), rect, quad: [[x, 20.0], [x + 5.0, 20.0], [x + 5.0, 10.0], [x, 10.0]], direction: [1.0, 0.0] }
    }

    #[test]
    fn labels_take_the_text_inside_the_box_on_one_line() {
        let mut text = PageText::default();
        for (i, c) in "LP-1 MDP".chars().filter(|c| !c.is_whitespace()).enumerate() {
            text.glyphs.push(glyph(c, i as f32 * 5.0));
            text.line_of.push(0);
            text.space_before.push(i == 4);
        }
        assert_eq!(label_inside(&text, [0.0, 0.0, 100.0, 30.0]), "LP-1 MDP");
        assert_eq!(label_inside(&text, [0.0, 0.0, 19.0, 30.0]), "LP-1");
        assert_eq!(label_inside(&text, [500.0, 0.0, 600.0, 30.0]), "");
    }

    #[test]
    fn a_click_picks_the_smallest_box_under_it_on_its_page() {
        let mark = |page: usize, index: usize, rect: [f64; 4]| Mark {
            page,
            index,
            id: String::new(),
            status: Status::Included,
            label: String::new(),
            comment: String::new(),
            author: String::new(),
            rect,
        };
        let marks = [mark(0, 3, [0.0, 0.0, 100.0, 100.0]), mark(0, 7, [40.0, 40.0, 60.0, 60.0]), mark(1, 2, [0.0, 0.0, 500.0, 500.0])];
        assert_eq!(mark_at(&marks, 0, 50.0, 50.0), Some(7), "the inner box");
        assert_eq!(mark_at(&marks, 0, 10.0, 10.0), Some(3), "the outer box");
        assert_eq!(mark_at(&marks, 0, 100.0, 100.0), Some(3), "edges count");
        assert_eq!(mark_at(&marks, 0, 150.0, 10.0), None, "outside every box");
        assert_eq!(mark_at(&marks, 1, 50.0, 50.0), Some(2), "only this page's boxes");
        assert_eq!(mark_at(&[], 0, 1.0, 1.0), None);
    }

    #[test]
    fn status_colours_are_opaque_and_distinct() {
        let colours: Vec<Color32> = Status::ALL.into_iter().map(color).collect();
        assert!(colours.iter().all(|c| c.a() == 255));
        assert_ne!(colours[0], colours[1]);
        assert_ne!(colours[1], colours[2]);
    }
}
