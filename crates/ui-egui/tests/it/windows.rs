//! Atlas fork: several windows (`atlas/windows.rs`). A tab dragged out of the strip into a window
//! of its own, dragged onto another window, the Window menu's commands, and what closing and
//! quitting ask. The extra windows are embedded in the main one here (egui's fallback where a
//! backend has no windows), at the place a real window would get, so the drops aim at real tab
//! rects.

use std::sync::Arc;

use craft::host::{Picked, ScriptedFiles};
use craft::ui::dialog::UnsavedChangesDialog;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pdfcraft_ui_egui::{PdfCraftApp, WindowId, WindowOp};

const PDF: &[u8] = include_bytes!("../data/form.pdf");

fn harness_with(app: impl FnOnce() -> PdfCraftApp + 'static, names: &[&str]) -> Harness<'static, PdfCraftApp> {
    let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        for name in &names {
            app.open_bytes(&egui::Context::default(), name, None, PDF.to_vec()).unwrap();
        }
        app
    });
    // Fonts install on frame 1 and apply on frame 2.
    h.run_steps(4);
    h
}

fn harness(names: &[&str]) -> Harness<'static, PdfCraftApp> {
    harness_with(crate::support::inline_app, names)
}

fn names(app: &PdfCraftApp) -> Vec<String> {
    app.views.iter().filter_map(|v| app.session.get(v.id)).map(|d| d.name.clone()).collect()
}

fn names_in(h: &mut Harness<'static, PdfCraftApp>, window: WindowId) -> Vec<String> {
    h.state_mut().with_window(window, |a| names(a)).expect("window exists")
}

fn tab_rect(h: &Harness<'static, PdfCraftApp>, name: &str) -> egui::Rect {
    h.get_by_role_and_label(Role::Tab, name).rect()
}

fn escape(h: &mut Harness<'static, PdfCraftApp>) {
    h.event(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE });
    h.run_steps(1);
    h.event(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE });
    h.run_steps(1);
}

/// Press on the tab `name`, move to `to` in steps (pressing Escape on the way when `cancel`),
/// and release there when `release`.
fn drag_tab(h: &mut Harness<'static, PdfCraftApp>, name: &str, to: egui::Pos2, cancel: bool, release: bool) {
    let from = tab_rect(h, name).center();
    h.event(egui::Event::PointerMoved(from));
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.run_steps(1);
    for k in 1..=6 {
        h.event(egui::Event::PointerMoved(from.lerp(to, k as f32 / 6.0)));
        h.run_steps(1);
        if cancel && k == 4 {
            escape(h);
        }
    }
    if release {
        h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
        h.run_steps(4);
    }
}

fn second_window(h: &Harness<'static, PdfCraftApp>) -> WindowId {
    let ids = h.state().window_ids();
    assert_eq!(ids.len(), 2, "one window besides the main one: {ids:?}");
    ids[1]
}

/// Run command `id` in window `window`.
fn execute_in(h: &mut Harness<'static, PdfCraftApp>, window: WindowId, id: &str) -> bool {
    let ctx = h.ctx.clone();
    h.state_mut().with_window(window, |a| a.execute(&ctx, id)).expect("window exists")
}

fn apply_ops(h: &mut Harness<'static, PdfCraftApp>) {
    let ctx = h.ctx.clone();
    h.state_mut().apply_window_ops(&ctx);
}

#[test]
fn dragging_a_tab_below_the_strip_opens_it_in_a_window_of_its_own() {
    let mut h = harness(&["first.pdf", "middle.pdf", "last.pdf"]);
    let ids: Vec<_> = h.state().views.iter().map(|v| v.id).collect();
    assert_eq!(h.state().active_ids().map(|(_, id)| id), Some(ids[2]));
    let strip = tab_rect(&h, "first.pdf");
    // Well past the strip's 40 pt detach zone, still inside the window.
    let to = egui::pos2(strip.center().x + 200.0, strip.bottom() + 160.0);
    drag_tab(&mut h, "first.pdf", to, false, true);
    assert_eq!(h.state().window_count(), 2);
    assert_eq!(h.state().current_window(), WindowId::ROOT, "between frames the main window is current");
    assert_eq!(names(h.state()), ["middle.pdf", "last.pdf"]);
    // Pressing first.pdf brought it forward, as pressing a tab does: once it leaves, its
    // neighbour shows in its place.
    assert_eq!(h.state().active_ids().map(|(_, id)| id), Some(ids[1]), "the tab next to the one that left shows");
    let second = second_window(&h);
    assert_eq!(names_in(&mut h, second), ["first.pdf"]);
    assert_eq!(h.state().window_of_doc(ids[0]), Some(second));
    assert_eq!(h.state().session.docs().len(), 3, "moving a tab closes nothing");
    assert!(h.state().session.docs().iter().all(|d| !d.dirty));
    h.run_steps(2);
    // The new window shows the tab, below the main window's strip (so that strip stays usable).
    let moved = tab_rect(&h, "first.pdf");
    assert!(moved.top() > strip.bottom() + 40.0, "the tab is in the new window: {moved:?} under {strip:?}");
    assert_eq!(h.state().focused_window(), second);
}

#[test]
fn a_tab_dropped_on_another_window_joins_its_strip_where_the_pointer_is() {
    let mut h = harness(&["first.pdf", "middle.pdf", "last.pdf"]);
    let ids: Vec<_> = h.state().views.iter().map(|v| v.id).collect();
    // first.pdf into a window of its own, low enough that its strip is clear of the main strip.
    h.state_mut().queue_window_op(WindowOp::MoveTab { doc: ids[0], from: WindowId::ROOT, to: None, at: Some(egui::pos2(700.0, 520.0)) });
    apply_ops(&mut h);
    h.run_steps(3);
    let second = second_window(&h);
    let first_tab = tab_rect(&h, "first.pdf");
    assert!(first_tab.top() > 100.0, "the second window's strip lies below the main one's: {first_tab:?}");
    // middle.pdf onto the second window's strip, right of first.pdf: it lands after it.
    let to = first_tab.right_center() + egui::vec2(30.0, 0.0);
    drag_tab(&mut h, "middle.pdf", to, false, true);
    assert_eq!(h.state().window_count(), 2, "no third window");
    assert_eq!(names(h.state()), ["last.pdf"]);
    assert_eq!(names_in(&mut h, second), ["first.pdf", "middle.pdf"]);
    assert_eq!(h.state_mut().with_window(second, |a| a.active), Some(Some(1)), "the dropped tab is the active one there");
    assert_eq!(h.state().focused_window(), second);
    assert_eq!(h.state().session.docs().len(), 3);
    h.run_steps(2);
    // last.pdf onto the second window's document area: after the last tab.
    let body = egui::pos2(first_tab.center().x, first_tab.bottom() + 300.0);
    drag_tab(&mut h, "last.pdf", body, false, true);
    assert_eq!(names_in(&mut h, second), ["first.pdf", "middle.pdf", "last.pdf"]);
    assert!(h.state().views.is_empty() && h.state().active.is_none(), "the main window shows Home");
    assert_eq!(h.state().window_count(), 2, "the main window stays, empty");
}

/// Move the held pointer to `to` in steps.
fn carry(h: &mut Harness<'static, PdfCraftApp>, from: egui::Pos2, to: egui::Pos2) {
    for k in 1..=4 {
        h.event(egui::Event::PointerMoved(from.lerp(to, k as f32 / 4.0)));
        h.run_steps(1);
    }
    h.run_steps(2);
}

fn release(h: &mut Harness<'static, PdfCraftApp>, at: egui::Pos2) {
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run_steps(4);
}

/// Atlas fork: a tab dragged out of its window is in a window of its own before the button comes up, and
/// that window keeps the tab under the pointer wherever it goes.
#[test]
fn a_tab_dragged_out_of_the_window_comes_along_in_its_own_window() {
    let mut h = harness(&["first.pdf", "middle.pdf", "last.pdf"]);
    // Past the window's left edge (where another monitor would be).
    let out = egui::pos2(-150.0, 300.0);
    drag_tab(&mut h, "first.pdf", out, false, false);
    h.run_steps(3);
    assert_eq!(h.state().window_count(), 2, "the window opened while the button is held");
    assert_eq!(names(h.state()), ["middle.pdf", "last.pdf"]);
    let second = second_window(&h);
    assert_eq!(names_in(&mut h, second), ["first.pdf"]);
    let near = |h: &Harness<'static, PdfCraftApp>, p: egui::Pos2| {
        let tab = tab_rect(h, "first.pdf");
        assert!((tab.center() - p).length() < 4.0, "the tab {tab:?} is under the pointer {p:?}");
    };
    // Back over the window's pages: the window comes along (here it is drawn inside the main
    // window, which keeps it on screen, so it is checked where the main window can show it).
    let inside = egui::pos2(420.0, 260.0);
    carry(&mut h, out, inside);
    near(&h, inside);
    let further = inside + egui::vec2(140.0, 70.0);
    carry(&mut h, inside, further);
    near(&h, further);
    release(&mut h, further);
    assert_eq!(h.state().window_count(), 2);
    assert_eq!(names_in(&mut h, second), ["first.pdf"]);
    assert_eq!(h.state().focused_window(), second);
    near(&h, further);
}

/// Atlas fork: a carried tab dropped back on the strip it came from goes where the pointer is, and its
/// window closes; Escape while carrying puts it back where it was.
#[test]
fn a_carried_tab_goes_back_onto_a_strip_or_home_on_escape() {
    let mut h = harness(&["first.pdf", "middle.pdf", "last.pdf"]);
    let ids: Vec<_> = h.state().views.iter().map(|v| v.id).collect();
    let strip = tab_rect(&h, "first.pdf");
    let after_last = tab_rect(&h, "last.pdf").right_center() + egui::vec2(20.0, 0.0);
    let out = egui::pos2(strip.center().x, -120.0);
    drag_tab(&mut h, "first.pdf", out, false, false);
    h.run_steps(3);
    assert_eq!(h.state().window_count(), 2);
    carry(&mut h, out, after_last);
    assert_eq!(h.state().window_count(), 2, "still carried while held over the strip");
    release(&mut h, after_last);
    assert_eq!(h.state().window_count(), 1, "the carrying window closed");
    assert_eq!(h.state().views.iter().map(|v| v.id).collect::<Vec<_>>(), [ids[1], ids[2], ids[0]]);
    // Out again, then Escape: back at the end, where it was.
    let out = egui::pos2(1600.0, 300.0);
    drag_tab(&mut h, "first.pdf", out, false, false);
    h.run_steps(3);
    assert_eq!(h.state().window_count(), 2);
    h.event(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE });
    h.run_steps(3);
    assert_eq!(h.state().window_count(), 1);
    assert_eq!(h.state().views.iter().map(|v| v.id).collect::<Vec<_>>(), [ids[1], ids[2], ids[0]]);
    release(&mut h, out);
    assert_eq!(h.state().window_count(), 1, "releasing after Escape changes nothing");
    let ctx = h.ctx.clone();
    assert!(!h.state().tab_drag_in_progress(&ctx));
}

#[test]
fn escape_cancels_a_tab_drag_and_a_short_drag_only_reorders() {
    let mut h = harness(&["first.pdf", "middle.pdf", "last.pdf"]);
    let ids: Vec<_> = h.state().views.iter().map(|v| v.id).collect();
    let strip = tab_rect(&h, "first.pdf");
    // Dropped just under the strip (inside the detach zone), past middle.pdf: a reorder.
    let to = egui::pos2(tab_rect(&h, "middle.pdf").right() + 10.0, strip.bottom() + 20.0);
    drag_tab(&mut h, "first.pdf", to, false, true);
    assert_eq!(h.state().window_count(), 1);
    assert_eq!(h.state().views.iter().map(|v| v.id).collect::<Vec<_>>(), [ids[1], ids[0], ids[2]]);
    // Escape on the way out: releasing far below the strip changes nothing.
    let far = egui::pos2(strip.center().x, strip.bottom() + 200.0);
    drag_tab(&mut h, "last.pdf", far, true, true);
    assert_eq!(h.state().window_count(), 1);
    assert_eq!(h.state().views.iter().map(|v| v.id).collect::<Vec<_>>(), [ids[1], ids[0], ids[2]]);
    let ctx = h.ctx.clone();
    assert!(!h.state().tab_drag_in_progress(&ctx), "the drag is over");
}

#[test]
fn closing_a_window_with_unsaved_changes_asks_first() {
    let mut h = harness(&["a.pdf", "b.pdf"]);
    let ctx = h.ctx.clone();
    let b = h.state().views[1].id;
    h.state_mut().queue_window_op(WindowOp::MoveTab { doc: b, from: WindowId::ROOT, to: None, at: None });
    apply_ops(&mut h);
    h.run_steps(2);
    let second = second_window(&h);
    h.state_mut().session.apply(b, pdfcraft_engine::Edit::InsertBlankPage { at: 0, width: 300.0, height: 400.0 }).unwrap();
    assert!(h.state_mut().any_unsaved_work());
    assert!(h.state().first_dirty().is_none(), "the main window's own tab is clean");
    // Window ▸ Close window from the second window: the question first.
    assert!(execute_in(&mut h, second, "window.close"));
    apply_ops(&mut h);
    h.run_steps(2);
    assert_eq!(h.state().window_count(), 2, "the window stays while it asks");
    assert_eq!(h.state_mut().with_window(second, |a| a.dialogs.is_open::<UnsavedChangesDialog>()), Some(true));
    assert!(!h.state().dialogs.is_open::<UnsavedChangesDialog>(), "the question is the second window's");
    // Cancel keeps everything.
    assert_eq!(h.state_mut().with_window(second, |a| a.dialogs.cancel::<UnsavedChangesDialog>(&ctx)), Some(true));
    h.run_steps(3);
    assert_eq!(h.state().window_count(), 2);
    assert!(h.state().session.get(b).is_some_and(|d| d.dirty));
    // Don't save: the tab goes, and the window with it.
    assert!(execute_in(&mut h, second, "window.close"));
    h.run_steps(2);
    h.get_by_label("Don't save").click();
    h.run_steps(4);
    assert_eq!(h.state().window_count(), 1);
    assert!(h.state().session.get(b).is_none(), "b.pdf closed with its window");
    assert_eq!(names(h.state()), ["a.pdf"]);
    assert_eq!(h.state().focused_window(), WindowId::ROOT);
}

#[test]
fn quitting_asks_about_unsaved_documents_in_every_window() {
    let mut h = harness(&["a.pdf", "b.pdf", "c.pdf"]);
    let ctx = h.ctx.clone();
    let (b, c) = (h.state().views[1].id, h.state().views[2].id);
    h.state_mut().queue_window_op(WindowOp::MoveTab { doc: b, from: WindowId::ROOT, to: None, at: None });
    h.state_mut().queue_window_op(WindowOp::MoveTab { doc: c, from: WindowId::ROOT, to: None, at: None });
    apply_ops(&mut h);
    h.run_steps(2);
    assert_eq!(h.state().window_count(), 3);
    h.state_mut().session.apply(c, pdfcraft_engine::Edit::InsertBlankPage { at: 0, width: 300.0, height: 400.0 }).unwrap();
    assert!(!h.state_mut().request_quit(&ctx), "there is something to ask about");
    // Every tab is back in the main window, so the questions can bring each one forward.
    assert_eq!(h.state().window_count(), 1);
    assert_eq!(names(h.state()), ["a.pdf", "b.pdf", "c.pdf"]);
    assert!(h.state().dialogs.is_open::<UnsavedChangesDialog>());
    assert_eq!(h.state().first_dirty(), Some(2));
    h.run_steps(2);
    assert!(h.query_all_by_label_contains("Save changes to “c.pdf”").next().is_some(), "the question names c.pdf");
}

#[test]
fn the_window_commands_move_merge_and_close() {
    let mut h = harness(&["a.pdf", "b.pdf"]);
    let (a, b) = (h.state().views[0].id, h.state().views[1].id);
    h.state_mut().active = Some(0);
    assert!(execute_in(&mut h, WindowId::ROOT, "window.move_tab_new"));
    apply_ops(&mut h);
    h.run_steps(2);
    assert_eq!(h.state().window_count(), 2);
    let second = second_window(&h);
    assert_eq!(h.state().window_of_doc(a), Some(second));
    assert_eq!(names(h.state()), ["b.pdf"]);
    // The only tab of the second window may not leave it for a third window.
    assert!(!execute_in(&mut h, second, "window.move_tab_new"), "disabled: that tab is the window");
    apply_ops(&mut h);
    assert_eq!(h.state().window_count(), 2);
    // Merge all windows from the second window: everything comes home.
    assert!(execute_in(&mut h, second, "window.merge_all"));
    apply_ops(&mut h);
    assert_eq!(h.state().window_count(), 1);
    assert_eq!(names(h.state()), ["b.pdf", "a.pdf"]);
    assert_eq!(h.state().session.docs().len(), 2);
    assert!(!execute_in(&mut h, WindowId::ROOT, "window.merge_all"), "nothing to merge: disabled");
    // Close window on a clean second window closes it and its document.
    h.state_mut().queue_window_op(WindowOp::MoveTab { doc: b, from: WindowId::ROOT, to: None, at: None });
    apply_ops(&mut h);
    h.run_steps(2);
    let second = second_window(&h);
    assert!(execute_in(&mut h, second, "window.close"));
    apply_ops(&mut h);
    assert_eq!(h.state().window_count(), 1);
    assert!(h.state().session.get(b).is_none());
    assert_eq!(names(h.state()), ["a.pdf"]);
    h.run_steps(2);
    assert_eq!(h.query_all_by_role_and_label(Role::Tab, "b.pdf").count(), 0);
}

/// The reading-colours preference reaches the documents of every window, not only the current
/// one's.
#[test]
fn reading_colours_apply_to_the_documents_of_every_window() {
    let mut h = harness(&["a.pdf", "b.pdf"]);
    let (a, b) = (h.state().views[0].id, h.state().views[1].id);
    h.state_mut().active = Some(0);
    assert!(execute_in(&mut h, WindowId::ROOT, "window.move_tab_new"));
    apply_ops(&mut h);
    h.run_steps(2);
    assert_eq!(h.state().window_of_doc(a), Some(second_window(&h)));
    h.state_mut().set_reading_colors(pdfcraft_render::ReadingColors::YELLOW_ON_BLACK);
    h.run_steps(1);
    for id in [a, b] {
        assert_eq!(h.state().session.reading_colors(id), Some(pdfcraft_render::ReadingColors::YELLOW_ON_BLACK));
    }
    assert_eq!(h.state().current_window(), WindowId::ROOT, "the main window's state is back in place");
}

/// A file chosen in a picker asked from a window opens in that window, and the pick's follow-up
/// runs with that window's state, although the main window's state is loaded when the choice
/// arrives.
#[test]
fn a_file_picked_from_a_window_opens_there() {
    let dir = std::env::temp_dir().join(format!("pdfcraft-window-pick-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("c.pdf");
    std::fs::write(&path, PDF).unwrap();
    let files = Arc::new(ScriptedFiles::answering([Picked::Paths(vec![path.clone()])]));
    let mut h = harness_with(move || crate::support::test_app(crate::support::host_with_files(files)), &["a.pdf", "b.pdf"]);
    h.state_mut().active = Some(0);
    assert!(execute_in(&mut h, WindowId::ROOT, "window.move_tab_new"));
    apply_ops(&mut h);
    h.run_steps(2);
    let second = second_window(&h);
    // File ▸ Open from the second window; the choice arrives on a later frame, with the main
    // window's state loaded.
    assert!(execute_in(&mut h, second, "file.open"));
    assert_eq!(h.state().current_window(), WindowId::ROOT);
    for _ in 0..300 {
        h.run_steps(1);
        if h.state().session.docs().len() == 3 {
            break;
        }
    }
    assert_eq!(h.state().session.docs().len(), 3, "c.pdf opened");
    h.run_steps(2);
    assert_eq!(names_in(&mut h, second), ["a.pdf", "c.pdf"], "in the window that asked");
    assert_eq!(names(h.state()), ["b.pdf"], "not in the main window");
    let _ = std::fs::remove_dir_all(dir);
}

/// A PDF whose pages are `widths` points wide (and 300 tall), so a test can tell them apart.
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

fn widths(h: &Harness<'static, PdfCraftApp>, id: pdfcraft_engine::DocId) -> Vec<u32> {
    h.state().session.get(id).expect("the document is open").info.pages.iter().map(|p| p.width.round() as u32).collect()
}

/// target.pdf (pages 401 and 402 points wide) in the main window and source.pdf (301, 302, 303)
/// in a second window at its left, both with the Pages panel open. The main window's Pages
/// panel stays clear of the second window.
fn page_windows() -> (Harness<'static, PdfCraftApp>, pdfcraft_engine::DocId, pdfcraft_engine::DocId, WindowId) {
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(|cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let ctx = egui::Context::default();
        let mut app = crate::support::inline_app();
        app.set_option(&ctx, "language", "en").unwrap();
        app.set_option(&ctx, "panel", "pages").unwrap();
        app.open_bytes(&ctx, "source.pdf", None, pages_pdf(&[301, 302, 303])).unwrap();
        app.open_bytes(&ctx, "target.pdf", None, pages_pdf(&[401, 402])).unwrap();
        app
    });
    h.run_steps(4);
    let (source, target) = (h.state().views[0].id, h.state().views[1].id);
    h.state_mut().queue_window_op(WindowOp::MoveTab { doc: source, from: WindowId::ROOT, to: None, at: Some(egui::pos2(200.0, 150.0)) });
    apply_ops(&mut h);
    h.run_steps(4);
    let second = second_window(&h);
    assert_eq!(h.state().active_ids().map(|(_, id)| id), Some(target));
    (h, source, target, second)
}

/// The thumbnail labelled `label` whose centre lies inside (or outside) `area`.
fn thumbnail(h: &Harness<'static, PdfCraftApp>, label: &str, area: egui::Rect, inside: bool) -> egui::Rect {
    h.get_all_by_label(label).map(|n| n.rect()).find(|r| area.contains(r.center()) == inside).expect("the thumbnail shows")
}

/// Where window `id`, embedded in the main one, is drawn.
fn window_area(h: &Harness<'static, PdfCraftApp>, id: WindowId) -> egui::Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique(id.viewport()))).expect("the window is drawn")
}

/// Press at `from` and move to `to` in steps, pressing Escape on the way when `cancel`; the
/// button stays down.
fn hold_pages(h: &mut Harness<'static, PdfCraftApp>, from: egui::Pos2, to: egui::Pos2, cancel: bool) {
    h.event(egui::Event::PointerMoved(from));
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.run_steps(1);
    for k in 1..=10 {
        h.event(egui::Event::PointerMoved(from.lerp(to, k as f32 / 10.0)));
        h.run_steps(1);
        if cancel && k == 8 {
            escape(h);
        }
    }
    h.run_steps(2);
}

/// A thumbnail dragged from a second window's Pages panel onto the main window's
/// copies the page into the main window's document at the gap under the pointer, marked while
/// the button is held; the document it came from keeps its pages.
#[test]
fn a_thumbnail_dragged_onto_another_windows_pages_panel_is_copied_there() {
    let (mut h, source, target, second) = page_windows();
    let area = window_area(&h, second);
    let from = thumbnail(&h, "Page 1", area, true).center();
    // Just above the middle of target.pdf's second thumbnail: between its two pages.
    let to = thumbnail(&h, "Page 2", area, false).center() - egui::vec2(0.0, 10.0);
    hold_pages(&mut h, from, to, false);
    assert!(
        matches!(craft::ui::runtime::drag::mark(&h.ctx), Some(craft::ui::runtime::drag::DropMark::Line { .. })),
        "a line marks where the page goes"
    );
    assert_eq!(widths(&h, target), [401, 402], "nothing changes before the button comes up");
    release(&mut h, to);
    assert_eq!(widths(&h, target), [401, 301, 402], "source.pdf's page 1 is copied in between");
    assert_eq!(widths(&h, source), [301, 302, 303], "source.pdf keeps its pages where they were");
    assert_eq!(h.state().views[0].target_pages(), vec![1], "the copy is selected");
    assert_eq!(h.state().window_of_doc(source), Some(second), "no tab moved");
    // One Undo in target.pdf takes the copy out.
    let ctx = h.ctx.clone();
    h.state_mut().execute(&ctx, "edit.undo");
    assert_eq!(widths(&h, target), [401, 402]);
}

/// A thumbnail let go on another window's page view goes in beside the page under
/// the pointer: before it over its upper half, after it over its lower half.
#[test]
fn a_thumbnail_dragged_onto_another_windows_page_view_goes_beside_the_page_under_the_pointer() {
    for (upper, expected) in [(true, [401, 301, 402]), (false, [401, 402, 301])] {
        let (mut h, source, target, second) = page_windows();
        let area = window_area(&h, second);
        let from = thumbnail(&h, "Page 1", area, true).center();
        // target.pdf's page 2, clear of the second window and its resize margin.
        let (_, page) = h.state().views[0].visible_page_rects().into_iter().find(|(p, _)| *p == 1).expect("page 2 shows");
        let half = if upper { egui::Rect::from_min_max(page.min, egui::pos2(page.max.x, page.center().y)) } else { page };
        let to = egui::pos2(page.center().x, if upper { area.bottom() + 30.0 } else { page.center().y + 30.0 });
        assert!(half.contains(to) && !area.contains(to) && h.state().views[0].viewport_rect().contains(to), "{to:?} in {half:?}");
        hold_pages(&mut h, from, to, false);
        release(&mut h, to);
        assert_eq!(widths(&h, target), expected, "upper half: {upper}");
        assert_eq!(widths(&h, source), [301, 302, 303]);
    }
}

/// Escape while thumbnails are dragged over another window, or letting go where no
/// target takes them, copies nothing; a drag inside one window still reorders its pages.
#[test]
fn escape_or_a_drop_elsewhere_copies_nothing_and_a_drag_at_home_reorders() {
    let (mut h, source, target, second) = page_windows();
    let area = window_area(&h, second);
    let from = thumbnail(&h, "Page 1", area, true).center();
    let to = thumbnail(&h, "Page 2", area, false).center() - egui::vec2(0.0, 10.0);
    hold_pages(&mut h, from, to, true);
    release(&mut h, to);
    assert_eq!(widths(&h, target), [401, 402], "Escape cancelled the drag");
    // On the main window's tab strip, which takes tabs, not pages.
    let strip = tab_rect(&h, "target.pdf").right_center() + egui::vec2(80.0, 0.0);
    hold_pages(&mut h, from, strip, false);
    release(&mut h, strip);
    assert_eq!(widths(&h, target), [401, 402], "let go where nothing takes pages");
    assert_eq!(widths(&h, source), [301, 302, 303]);
    // target.pdf's first thumbnail onto the lower half of its second, in its own window: moved.
    let first = thumbnail(&h, "Page 1", area, false).center();
    let below = thumbnail(&h, "Page 2", area, false).center() + egui::vec2(0.0, 30.0);
    hold_pages(&mut h, first, below, false);
    release(&mut h, below);
    assert_eq!(widths(&h, target), [402, 401], "the main window's own drag moves its page");
    assert_eq!(widths(&h, source), [301, 302, 303]);
}

/// Atlas ▸ Compare drawing sets… finds the old set in another window, and the overlay opens in
/// the window the compare was chosen in.
#[test]
fn compare_drawing_sets_finds_the_old_set_in_another_window() {
    let mut h = harness(&["old.pdf", "new.pdf"]);
    let old = h.state().views[0].id;
    // Clear of the main window's menu bar.
    h.state_mut().queue_window_op(WindowOp::MoveTab { doc: old, from: WindowId::ROOT, to: None, at: Some(egui::pos2(900.0, 600.0)) });
    apply_ops(&mut h);
    h.run_steps(2);
    let second = second_window(&h);
    // A click on the main window's menu focuses it on a desktop; the embedded windows here don't.
    h.state_mut().queue_window_op(WindowOp::Focus(WindowId::ROOT));
    apply_ops(&mut h);
    h.run_steps(2);
    assert_eq!(names(h.state()), ["new.pdf"]);
    h.get_by_label("Atlas").click();
    h.run_steps(2);
    h.get_by_label("Compare drawing sets…").click();
    h.run_steps(6);
    // The sets are the same, so only an overlay of every sheet opens a tab.
    h.get_by_label("Only sheets that changed").click();
    h.run_steps(2);
    h.get_by_label("Compare").click();
    for _ in 0..600 {
        h.run_steps(1);
        if h.state().session.docs().len() == 3 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    h.run_steps(2);
    assert_eq!(names(h.state()), ["new.pdf", "Compare - new.pdf"], "the overlay opens in the main window");
    assert_eq!(names_in(&mut h, second), ["old.pdf"]);
}
