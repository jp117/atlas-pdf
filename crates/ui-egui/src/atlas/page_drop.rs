//! Atlas fork: page thumbnails dragged from one window's Pages panel into another window's document.
//!
//! The pages are copied, as Copy then Paste after would: the source document keeps them, and the
//! target gets them where they are let go, with colliding form fields renamed. One Undo in the
//! target takes them out again.
//!
//! The Pages panel's thumbnails drag as a craft list drag: a `ListDrag<usize>` of page indices,
//! named by the panel's grid id. craft's drag session is one per app and spans its windows. The
//! window the drag began in keeps the pointer (X11's implicit grab, Windows' mouse capture), and
//! every other window sees it through the desktop pointer (`WindowHost::pointer_in`), registers
//! its drop targets and takes the drop when the button comes up. So each window's Pages panel and
//! page view register a target here that takes thumbnails from another window's Pages panel:
//! - over the Pages panel, they go to the gap between thumbnails nearest the pointer;
//! - over the page view, before the page under the pointer when the pointer is in its upper
//!   half, after it otherwise.
//!
//! craft keeps no public record of where a collection drew each item, but its hit record of the
//! last pass (`pointer::shapes_at`) names the thumbnail under a point by its item id, which a
//! collection derives from the item's key (here the page index). The Pages panel's target asks
//! it down the middle of the panel's single column to find the thumbnail under the pointer and
//! its ends. The page view's target reads where its pages were drawn from the view.
//!
//! The target marks the place with an insertion line and says the pages will be copied. A drag
//! inside its own window is that panel's own (PdfCraft's reorder): no target here takes it.
//! Escape ends the drag, as it ends any craft drag. The drop waits in `AtlasState` until
//! [`apply`] runs after every window's pass, so no window's document changes under its pass.
//!
//! Where the desktop keeps window positions to itself (Wayland), no window can say where the
//! pointer is in it, so the drag stays in its window; Copy and Paste after in the thumbnails'
//! menu do the same job there. The web build has one window, and nothing here runs.

use craft::behavior::DropOperation;
use craft::ui::contract::ListDrag;
use craft::ui::runtime::drag::{self, DropMark, DropTarget, DropZone};
use craft::ui::runtime::env::Env;
use egui::{Align2, Id, Pos2, Rect, Ui, vec2};
use pdfcraft_engine::{DocId, Edit, FieldConflicts};

use crate::PdfCraftApp;

/// Pages let go over another window's Pages panel or page view, for [`apply`].
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PageDrop {
    pub from: DocId,
    /// The pages, in page order, each once.
    pub pages: Vec<usize>,
    pub to: DocId,
    /// The tab of `to` they were let go on (its view key).
    pub tab: u64,
    /// The gap they go to: 0 is before the first page, the page count after the last.
    pub at: usize,
}

/// Where a drop lands: the gap, and the insertion line that marks it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Landed {
    at: usize,
    line: [Pos2; 2],
}

/// A target over the pages a window shows (thumbnails or the pages themselves), taking pages
/// dragged from the Pages panel `list` of another window. `land` says where pages let go at a
/// point (in the target's layer space) land.
struct Landing<'a> {
    list: Id,
    land: &'a dyn Fn(Pos2) -> Option<Landed>,
}

impl DropTarget<ListDrag<usize>> for Landing<'_> {
    type Drop = Landed;

    fn accept(&self, payload: &ListDrag<usize>, at: Pos2, _: DropOperation) -> Option<Landed> {
        if payload.list != self.list || payload.keys.is_empty() {
            return None;
        }
        (self.land)(at)
    }

    fn mark(&self, drop: &Landed) -> DropMark {
        DropMark::line(drop.line[0], drop.line[1])
    }
}

/// Where pages let go at `at` land among the pages shown at `spots`: before the page nearest the
/// pointer when the pointer is above its middle, after it otherwise. `None` when no page shows.
fn landing(spots: &[(usize, Rect)], at: Pos2) -> Option<Landed> {
    let (page, rect) = spots.iter().min_by(|(_, a), (_, b)| a.distance_sq_to_pos(at).total_cmp(&b.distance_sq_to_pos(at)))?;
    let after = at.y >= rect.center().y;
    let y = if after { rect.bottom() + 2.0 } else { rect.top() - 2.0 };
    Some(Landed { at: if after { page + 1 } else { *page }, line: [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)] })
}

/// How far apart [`column_landing`] asks for the thumbnail at a height, in points.
const PROBE_STEP: f32 = 2.0;

/// Where pages let go at the height `at` land in a column of thumbnails between the heights
/// `span`, with the height of the line that marks the gap. `page_at` says which thumbnail lies at
/// a height (`None` between thumbnails). Over a thumbnail: before it in its upper half, after it
/// in its lower half. Between thumbnails: next to the nearer one. `None` when no thumbnail shows.
fn column_landing(page_at: &dyn Fn(f32) -> Option<usize>, span: (f32, f32), at: f32) -> Option<(usize, f32)> {
    let inside = |y: f32| y >= span.0 && y <= span.1;
    if let Some(page) = page_at(at) {
        // The ends of the thumbnail under the pointer.
        let end = |step: f32| {
            let mut y = at;
            while inside(y + step) && page_at(y + step) == Some(page) {
                y += step;
            }
            y
        };
        let (top, bottom) = (end(-PROBE_STEP), end(PROBE_STEP));
        return Some(if at >= (top + bottom) / 2.0 { (page + 1, bottom + PROBE_STEP) } else { (page, top - PROBE_STEP) });
    }
    // The nearest thumbnail going `step` at a time.
    let nearest = |step: f32| {
        let mut y = at + step;
        while inside(y) {
            if let Some(page) = page_at(y) {
                return Some((page, y));
            }
            y += step;
        }
        None
    };
    match (nearest(-PROBE_STEP), nearest(PROBE_STEP)) {
        (Some((_, high)), Some((below, low))) if at - high > low - at => Some((below, (high + low) / 2.0)),
        (Some((above, high)), Some((_, low))) => Some((above + 1, (high + low) / 2.0)),
        (Some((above, high)), None) => Some((above + 1, high + PROBE_STEP)),
        (None, Some((below, low))) => Some((below, low - PROBE_STEP)),
        (None, None) => None,
    }
}

/// The document whose Pages panel in another window is the list `list`: the panel a drag came
/// from. A panel of the current window is never one (its drags are its own reorder), nor is
/// anything else that drags pages (Organize's grid).
fn source_doc(app: &PdfCraftApp, list: Id) -> Option<DocId> {
    super::windows::parked_tabs(app).find(|v| crate::canvas::organize::pages_panel_grid_id(v) == list).map(|v| v.id)
}

/// The id of the thumbnail of each of `count` pages in the Pages panel whose grid is `grid`, with
/// its page: a collection names each item by its key (`items::members::item_id` in craft-libs),
/// and the panel's keys are page indices. The hit record of the last pass (`shapes_at`) names
/// the thumbnail under a point by it.
fn thumbnail_ids(grid: Id, count: usize) -> std::collections::HashMap<Id, usize> {
    use std::hash::{Hash, Hasher};
    (0..count)
        .map(|page| {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            page.hash(&mut hasher);
            (craft::ui::runtime::memory::sub(grid, ("key", hasher.finish())), page)
        })
        .collect()
}

/// The Pages panel of the current window's active document was drawn as the grid `grid` in
/// `rect`: let it take thumbnails dragged from another window's Pages panel. `accepts`: its
/// document may take pages now (it may be assembled, and nothing is open over it).
pub(crate) fn panel(app: &mut PdfCraftApp, ui: &Ui, grid: Id, rect: Rect, accepts: bool) {
    if !PdfCraftApp::windows_supported() || !accepts {
        return;
    }
    let ctx = ui.ctx().clone();
    let Some(drag) = drag::active::<ListDrag<usize>>(&ctx) else { return };
    let Some(from) = source_doc(app, drag.list) else { return };
    let Some((index, to)) = app.active_ids() else { return };
    let Some(tab) = app.views.get(index).map(|v| v.view_key()) else { return };
    let ids = thumbnail_ids(grid, app.session.get(to).map_or(0, |d| d.info.pages.len()));
    let zone = rect.intersect(ui.clip_rect());
    // The panel's thumbnails are one column: its middle crosses every one.
    let x = zone.center().x;
    let page_at = |y: f32| craft::ui::runtime::pointer::shapes_at(&ctx, Pos2::new(x, y)).into_iter().find_map(|(owner, _)| ids.get(&owner).copied());
    let land = |at: Pos2| {
        let (gap, y) = column_landing(&page_at, (zone.top(), zone.bottom()), at.y)?;
        Some(Landed { at: gap, line: [Pos2::new(zone.left() + 4.0, y), Pos2::new(zone.right() - 4.0, y)] })
    };
    let drop = PageDrop { from, pages: drag.keys.clone(), to, tab, at: 0 };
    receive(app, ui, Id::unique(("atlas-page-drop", grid)), zone, &Landing { list: drag.list, land: &land }, drop);
}

/// The page view of the current window's tab `index` was drawn: let it take thumbnails dragged
/// from another window's Pages panel.
pub(crate) fn page_view(app: &mut PdfCraftApp, ui: &Ui, index: usize) {
    if !PdfCraftApp::windows_supported() {
        return;
    }
    let ctx = ui.ctx().clone();
    let Some(drag) = drag::active::<ListDrag<usize>>(&ctx) else { return };
    let Some(from) = source_doc(app, drag.list) else { return };
    let Some(view) = app.views.get(index).filter(|v| !v.organize) else { return };
    let (to, tab) = (view.id, view.view_key());
    let takes = app.session.get(to).is_some_and(|d| d.allows_assembly() && d.read_only_reason.is_none());
    if !takes || app.modal_open() || app.palette_open {
        return;
    }
    let (owner, zone, spots) = (Id::unique(("atlas-page-drop-view", view.view_key())), view.viewport_rect(), view.visible_page_rects());
    let land = |at: Pos2| landing(&spots, at);

    let drop = PageDrop { from, pages: drag.keys.clone(), to, tab, at: 0 };
    receive(app, ui, owner, zone, &Landing { list: drag.list, land: &land }, drop);
}

/// Register `target` over `zone` (in `ui`'s layer) as `owner`; a drop it takes is queued for
/// [`apply`] as `drop`, at the gap it lands at. While it would take the drop, the place is marked
/// (the framework draws the line) and named.
fn receive(app: &mut PdfCraftApp, ui: &Ui, owner: Id, zone: Rect, target: &Landing<'_>, mut drop: PageDrop) {
    let ctx = ui.ctx();
    let zone = zone.intersect(ui.clip_rect());
    if !zone.is_positive() {
        return;
    }
    let ordinal = drag::next_ordinal(ctx, owner);
    if let Some(landed) = drag::zone_target::<ListDrag<usize>, _>(ui, owner, DropZone::new(ui.layer_id(), zone), target) {
        drop.pages.sort_unstable();
        drop.pages.dedup();
        drop.at = landed.at;
        app.atlas.page_drop = Some(drop);
        ctx.request_repaint();
        return;
    }
    if drag::winning(ctx, owner, ordinal)
        && let Some(DropMark::Line { from, .. }) = drag::mark(ctx)
    {
        copy_label(ui, zone, from, drop.pages.len());
    }
}

/// "Copy 3 pages here" beside the insertion line starting at `at`, so the drop doesn't read as
/// a move.
fn copy_label(ui: &Ui, zone: Rect, at: Pos2, count: usize) {
    let text = if count == 1 { "Copy 1 page here".to_owned() } else { format!("Copy {count} pages here") };
    let tokens = &Env::of(ui).tokens;
    let colour = |c: [u8; 4]| egui::Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
    let painter = ui.painter().with_clip_rect(zone);
    let font = egui::TextStyle::Small.resolve(ui.style());
    let galley = painter.layout_no_wrap(text, font, colour(tokens.color.text.on_accent.0));
    let pill = Align2::LEFT_TOP.anchor_size(at + vec2(4.0, 4.0), galley.size() + vec2(8.0, 4.0));
    painter.rect_filled(pill, 3.0, colour(tokens.color.accent.solid.0));
    painter.galley(pill.min + vec2(4.0, 2.0), galley, egui::Color32::PLACEHOLDER);
    ui.ctx().request_repaint();
}

/// Copy the pages let go over another window this frame into their document. Runs once per
/// frame, after every window's pass.
pub(crate) fn apply(app: &mut PdfCraftApp, ctx: &egui::Context) {
    if let Some(drop) = app.atlas.page_drop.take() {
        insert(app, ctx, drop);
    }
}

/// Copy `drop`'s pages into its target document, in the window that shows it, as one edit;
/// the copies are selected and the window comes to the front.
pub(crate) fn insert(app: &mut PdfCraftApp, ctx: &egui::Context, drop: PageDrop) {
    let Some(source) = app.session.get(drop.from) else { return };
    let (name, bytes) = (source.name.clone(), source.bytes.clone());
    let Some(window) = app.window_of_doc(drop.to) else { return };
    let count = drop.pages.len();
    let done = app.with_window(window, |app| {
        // The tab let go on is the one to change: active already for its Pages panel, and made
        // active for split view's other pane, as a click there would.
        let tab = app.tab_with_key(drop.tab).filter(|&i| app.views.get(i).is_some_and(|v| v.id == drop.to));
        let allowed = app.session.get(drop.to).is_some_and(|d| d.allows_assembly() && d.read_only_reason.is_none());
        let Some(i) = tab.filter(|_| allowed && !app.modal_open()) else {
            app.notify("The document changed while you were dragging, so no pages were copied.");
            return false;
        };
        app.active = Some(i);
        let n = app.session.get(drop.to).map_or(0, |d| d.info.pages.len());
        let at = drop.at.min(n);
        let edit = Edit::InsertPagesFrom { name: name.clone(), bytes, pages: Some(drop.pages.clone()), at, field_conflicts: FieldConflicts::Rename };
        if !app.apply_edit(ctx, edit) {
            return false;
        }
        if let Some(view) = app.views.get_mut(i) {
            view.select_pages(&(at..at + count).collect::<Vec<_>>());
        }
        let what = if count == 1 { "1 page".to_owned() } else { format!("{count} pages") };
        app.notify(format!("Copied {what} from {name}"));
        true
    });
    if done == Some(true) {
        app.queue_window_op(crate::WindowOp::Focus(window));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::{WindowId, WindowOp};
    use egui::pos2;

    /// Three thumbnails 90 points tall, 10 apart.
    fn rows() -> Vec<(usize, Rect)> {
        (0..3).map(|i| (i, Rect::from_min_size(pos2(8.0, 100.0 + i as f32 * 100.0), vec2(80.0, 90.0)))).collect()
    }

    /// Over the page view, pages go before the page nearest the pointer over its upper half, after
    /// it over its lower half or past it.
    #[test]
    fn pages_land_in_the_page_view_beside_the_page_under_the_pointer() {
        let at = |y: f32| landing(&rows(), pos2(40.0, y)).map(|l| l.at);
        assert_eq!(at(110.0), Some(0), "over the first page's top");
        assert_eq!(at(180.0), Some(1), "over the first page's bottom");
        assert_eq!(at(195.0), Some(1), "between the first and second pages");
        assert_eq!(at(230.0), Some(1), "over the second page's top");
        assert_eq!(at(380.0), Some(3), "over the last page's bottom");
        assert_eq!(at(900.0), Some(3), "far below the last page");
        assert_eq!(landing(&[], pos2(40.0, 110.0)), None, "no page shows");
        // The mark is a line across the thumbnail, at the side the pages go.
        let first = landing(&rows(), pos2(40.0, 110.0)).unwrap();
        assert!(first.line[0].y < 100.0 && first.line[1].x > first.line[0].x);
    }

    /// In a column of thumbnails, pages go before the one under the pointer over its upper half,
    /// after it over its lower half, and next to the nearer one between two.
    #[test]
    fn pages_land_in_a_column_at_the_gap_nearest_the_pointer() {
        let page_at = |y: f32| rows().into_iter().find(|(_, r)| r.y_range().contains(y)).map(|(page, _)| page);
        let at = |y: f32| column_landing(&page_at, (50.0, 600.0), y).map(|(gap, _)| gap);
        assert_eq!(at(110.0), Some(0), "over the first thumbnail's top");
        assert_eq!(at(180.0), Some(1), "over the first thumbnail's bottom");
        assert_eq!(at(193.0), Some(1), "just below the first thumbnail");
        assert_eq!(at(198.0), Some(1), "just above the second thumbnail");
        assert_eq!(at(230.0), Some(1), "over the second thumbnail's top");
        assert_eq!(at(380.0), Some(3), "over the last thumbnail's bottom");
        assert_eq!(at(560.0), Some(3), "below the last thumbnail");
        assert_eq!(at(60.0), Some(0), "above the first thumbnail");
        assert_eq!(column_landing(&|_| None, (50.0, 600.0), 300.0), None, "no thumbnail shows");
        // The line lies at the thumbnail's edge, on the side the pages go.
        let (_, y) = column_landing(&page_at, (50.0, 600.0), 230.0).unwrap();
        assert!((y - 200.0).abs() <= PROBE_STEP * 2.0, "{y}");
    }

    /// The target takes a drag only from the list it was made for, and only of some pages.
    #[test]
    fn a_target_takes_only_the_other_panels_pages() {
        let list = Id::unique("other");
        let spots = rows();
        let land = |at: Pos2| landing(&spots, at);

        let target = Landing { list, land: &land };
        let op = DropOperation::Move;
        assert!(target.accept(&ListDrag::new(list, vec![2], 2), pos2(40.0, 110.0), op).is_some());
        assert!(target.accept(&ListDrag::new(Id::unique("organize"), vec![2], 2), pos2(40.0, 110.0), op).is_none());
        assert!(target.accept(&ListDrag::new(list, Vec::new(), 2), pos2(40.0, 110.0), op).is_none());
    }

    /// A PDF whose pages are `widths` points wide, so a test can tell them apart.
    fn pages_pdf(widths: &[u32]) -> Vec<u8> {
        let kids: Vec<String> = (0..widths.len()).map(|i| format!("{} 0 R", i + 3)).collect();
        let mut pdf = format!(
            "%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Kids [{}] /Count {} >> endobj\n",
            kids.join(" "),
            widths.len()
        );
        for (i, w) in widths.iter().enumerate() {
            pdf.push_str(&format!("{} 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} 300] >> endobj\n", i + 3));
        }
        pdf.push_str("trailer << /Root 1 0 R >>\n%%EOF");
        pdf.into_bytes()
    }

    fn widths(app: &PdfCraftApp, id: DocId) -> Vec<u32> {
        app.session.get(id).map(|d| d.info.pages.iter().map(|p| p.width.round() as u32).collect()).unwrap_or_default()
    }

    /// source.pdf in the main window, target.pdf moved to a second one.
    fn two_windows() -> (PdfCraftApp, egui::Context, DocId, DocId, WindowId) {
        let ctx = egui::Context::default();
        let mut app = PdfCraftApp::for_unit_tests();
        app.open_bytes(&ctx, "source.pdf", None, pages_pdf(&[301, 302, 303])).unwrap();
        app.open_bytes(&ctx, "target.pdf", None, pages_pdf(&[401, 402])).unwrap();
        let (source, target) = (app.views[0].id, app.views[1].id);
        app.queue_window_op(WindowOp::MoveTab { doc: target, from: WindowId::ROOT, to: None, at: None });
        app.apply_window_ops(&ctx);
        let second = app.window_of_doc(target).unwrap();
        (app, ctx, source, target, second)
    }

    /// Only a Pages panel of another window is a drag's source: the current window's own panel
    /// drags for its reorder, and Organize's grid drags pages too.
    #[test]
    fn only_another_windows_pages_panel_is_a_source() {
        let (mut app, _, source, target, second) = two_windows();
        let own = crate::canvas::organize::pages_panel_grid_id(&app.views[0]);
        let theirs = app.with_window(second, |a| crate::canvas::organize::pages_panel_grid_id(&a.views[0])).unwrap();
        assert_eq!(source_doc(&app, theirs), Some(target));
        assert_eq!(source_doc(&app, own), None, "the main window's own panel");
        assert_eq!(app.with_window(second, |a| source_doc(a, own)), Some(Some(source)), "seen from the second window");
        assert_eq!(source_doc(&app, Id::unique("organize grid")), None);
    }

    /// The copied pages go in at the gap, as one edit Undo takes back; the source keeps them,
    /// and the copies are selected.
    #[test]
    fn dropped_pages_are_copied_into_the_other_window_as_one_edit() {
        let (mut app, ctx, source, target, second) = two_windows();
        let tab = app.with_window(second, |a| a.views[0].view_key()).unwrap();
        insert(&mut app, &ctx, PageDrop { from: source, pages: vec![0, 2], to: target, tab, at: 1 });
        assert_eq!(widths(&app, target), [401, 301, 303, 402]);
        assert_eq!(widths(&app, source), [301, 302, 303], "the source keeps its pages");
        assert_eq!(app.with_window(second, |a| a.views[0].target_pages()), Some(vec![1, 2]), "the copies are selected");
        assert_eq!(app.current_window(), WindowId::ROOT);
        app.with_window(second, |a| a.execute(&ctx, "edit.undo"));
        assert_eq!(widths(&app, target), [401, 402], "one Undo takes them out");
        // A gap past the end, left by pages deleted mid-drag, puts them after the last page.
        insert(&mut app, &ctx, PageDrop { from: source, pages: vec![1], to: target, tab, at: 9 });
        assert_eq!(widths(&app, target), [401, 402, 302]);
        // The tab they were let go on closed meanwhile: nothing is copied.
        insert(&mut app, &ctx, PageDrop { from: source, pages: vec![1], to: target, tab: tab + 1000, at: 0 });
        assert_eq!(widths(&app, target), [401, 402, 302]);
    }
}
