//! Atlas fork: the takeoff tools in the window (the floating tool strip, the keys, the panel), and
//! the Layers panel for construction drawings.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pdfcraft_atlas::takeoff::Status;
use pdfcraft_ui_egui::{PdfCraftApp, QuickTool};

const PDF: &[u8] = b"%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 400 300] >> endobj\ntrailer << /Root 1 0 R >>\n%%EOF";

/// An app on the default host with test services, as `tests/page_shadows.rs` builds it.
fn new_app() -> PdfCraftApp {
    use craft::host::{AppInfo, Host, Wake};
    use craft::platform::clipboard::{Clipboard, SystemClipboard};
    use craft::platform::open::FileIntake;
    use craft::platform::watch::FileWatch;
    let host = Host::builder(AppInfo { id: "pdfcraft", name: "PdfCraft", version: "test" }).build();
    let services = pdfcraft_ui_egui::AppServices::new(
        Wake::none(),
        Clipboard::new(SystemClipboard::new()),
        None,
        None,
        FileIntake::new(Wake::none()).0,
        FileWatch::new(Wake::none()).inline(),
    );
    PdfCraftApp::with_host(std::sync::Arc::new(host), services)
}

fn install_runtime(ctx: &egui::Context) {
    let spec = craft::ui::InstallSpec::new(craft::host::target::ShellInfo::default(), std::sync::Arc::new(craft::window::system::NoWindows));
    craft::ui::shell::embed::install(ctx, spec, &pdfcraft_ui_egui::fonts::ui_fonts(pdfcraft_ui_egui::i18n::Lang::EN))
        .expect("the runtime installs on a fresh context");
}

fn harness() -> Harness<'static, PdfCraftApp> {
    harness_with(PDF.to_vec())
}

fn harness_with(pdf: Vec<u8>) -> Harness<'static, PdfCraftApp> {
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(|cc| {
        install_runtime(&cc.egui_ctx);
        let mut app = new_app();
        app.set_option(&cc.egui_ctx, "language", "en").unwrap();
        app.open_bytes(&cc.egui_ctx, "drawing.pdf", None, pdf).unwrap();
        app
    });
    h.run_steps(4);
    h
}

/// The side panel the dock shows, by its `RightPanel` name (`ui.state`'s `side_panel`).
fn side_panel(h: &Harness<'static, PdfCraftApp>) -> Option<String> {
    pdfcraft_ui_egui::side_panels::state(h.state())["side_panel"].as_str().map(str::to_owned)
}

#[test]
fn the_tool_strip_has_a_button_per_takeoff_status() {
    for status in Status::ALL {
        let mut h = harness();
        h.get_by_label(status.label()).click();
        h.run_steps(2);
        assert_eq!(h.state().quick_tool, QuickTool::Takeoff(status), "{status:?}");
    }
}

#[test]
fn keys_re_mark_the_selected_box_in_box_mode_and_delete_removes_it() {
    use pdfcraft_atlas::takeoff::NewMark;
    use pdfcraft_engine::Edit;
    let mut h = harness();
    let id = h.state().views[0].id;
    let mark = NewMark {
        page: 0,
        rect: [50.0, 50.0, 150.0, 120.0],
        status: Status::Included,
        label: "LP-1".into(),
        comment: "spare".into(),
        author: "T".into(),
    };
    h.state_mut().session.apply(id, Edit::AddTakeoffMark(mark)).unwrap();
    let marks = |h: &Harness<'static, PdfCraftApp>| h.state().session.get(id).unwrap().takeoff_marks().unwrap().marks;
    let index = marks(&h)[0].index;

    // A green box tool is active and the box is selected: 3 makes it red, label and comment kept.
    h.state_mut().quick_tool = QuickTool::Takeoff(Status::Included);
    h.state_mut().views[0].session.comments.select_only((0, index));
    h.key_press(egui::Key::Num3);
    h.run_steps(3);
    let m = &marks(&h)[0];
    assert_eq!((m.status, m.label.as_str(), m.comment.as_str()), (Status::Excluded, "LP-1", "spare"));
    assert_eq!(h.state().quick_tool, QuickTool::Takeoff(Status::Included), "the tool stays");

    // With nothing selected, a key picks the tool instead.
    h.state_mut().views[0].session.comments.clear_selection();
    h.key_press(egui::Key::Num2);
    h.run_steps(2);
    assert_eq!(h.state().quick_tool, QuickTool::Takeoff(Status::IncludedWithComments));
    assert_eq!(marks(&h)[0].status, Status::Excluded);

    // Delete removes the selected box.
    h.state_mut().views[0].session.comments.select_only((0, index));
    h.key_press(egui::Key::Delete);
    h.run_steps(3);
    assert!(marks(&h).is_empty());
}

/// The Takeoff panel is one of the side panels: picking a takeoff tool shows it in the side
/// panel's place, the rail's Takeoff button brings it back, and `panel` names it.
#[test]
fn a_takeoff_tool_opens_the_takeoff_side_panel_and_the_rail_reopens_it() {
    use pdfcraft_ui_egui::RightPanel;
    let takeoff = Some("Takeoff".to_owned());
    let mut h = harness();
    h.state_mut().choose_right_panel(None);
    h.run_steps(2);
    h.get_by_label(Status::Included.label()).click();
    h.run_steps(3);
    assert_eq!(side_panel(&h), takeoff);
    h.get_by_label("No takeoff marks yet.");

    h.state_mut().choose_right_panel(Some(RightPanel::Comments));
    h.run_steps(2);
    assert!(h.query_by_label("No takeoff marks yet.").is_none());
    h.get_by_label("Takeoff").click();
    h.run_steps(3);
    assert_eq!(side_panel(&h), takeoff);
    h.get_by_label("No takeoff marks yet.");

    h.state_mut().choose_right_panel(None);
    let ctx = h.ctx.clone();
    h.state_mut().set_option(&ctx, "panel", "takeoff").unwrap();
    assert_eq!(side_panel(&h), takeoff);
}

/// Comments belong to the quote, not to boxes: a yellow box goes on in one drag, like the others.
#[test]
fn a_yellow_box_is_added_in_one_drag_without_a_comment_prompt() {
    use egui::{Event, PointerButton};
    let mut h = harness();
    h.state_mut().quick_tool = QuickTool::Takeoff(Status::IncludedWithComments);
    h.run_steps(2);
    let id = h.state().views[0].id;
    let page = h.state().views[0].visible_page_rects()[0].1;
    let (from, to) = (page.center() - egui::vec2(30.0, 25.0), page.center() + egui::vec2(30.0, 25.0));
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(Event::PointerMoved(from));
    h.run_steps(1);
    h.event(button(from, true));
    h.run_steps(1);
    for k in 1..=8 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 8.0)));
        h.run_steps(1);
    }
    h.event(button(to, false));
    h.run_steps(4);
    let marks = h.state().session.get(id).unwrap().takeoff_marks().unwrap().marks;
    assert_eq!(marks.len(), 1, "the box is added straight away");
    assert_eq!((marks[0].status, marks[0].comment.as_str()), (Status::IncludedWithComments, ""));
    assert!(h.query_by_label("Comment").is_none(), "no comment prompt");
}

/// The layers of a combined drawing set, as a CAD export names them: power, two copies of the
/// walls (one per combined file), a sheet container and a door from an attached xref.
const LAYERS: [&str; 5] = ["E-POWR", "A-WALL", "A-WALL", "Page 1", "ARCH-BG|A-DOOR"];

/// One page with a layer per [`LAYERS`] entry, each drawing a band; all on.
fn drawing_set() -> Vec<u8> {
    let refs: Vec<String> = (0..LAYERS.len()).map(|n| format!("{} 0 R", n + 5)).collect();
    let props: Vec<String> = (0..LAYERS.len()).map(|n| format!("/L{n} {} 0 R", n + 5)).collect();
    let content: String = (0..LAYERS.len()).map(|n| format!("/OC /L{n} BDC 0 0 0 rg 20 {} 260 20 re f EMC ", 40 * n + 20)).collect();
    let mut objs = vec![
        format!("<< /Type /Catalog /Pages 2 0 R /OCProperties << /OCGs [{}] /D << >> >> >>", refs.join(" ")),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Contents 4 0 R /Resources << /Properties << {} >> >> >>", props.join(" ")),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
    ];
    objs.extend(LAYERS.iter().map(|name| format!("<< /Type /OCG /Name ({name}) >>")));
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
}

/// Whether each of [`LAYERS`] is shown, in order.
fn shown(h: &Harness<'static, PdfCraftApp>) -> Vec<bool> {
    let s = h.state();
    s.session.get(s.views[0].id).unwrap().info.layers.iter().map(|l| l.visible).collect()
}

fn click(h: &mut Harness<'static, PdfCraftApp>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

/// The Layers panel groups a drawing set's layers by trade with one row per name, and its presets
/// show and hide whole trades in one step, leaving the sheet containers on.
#[test]
fn the_layers_panel_groups_by_trade_and_its_presets_keep_sheets_on() {
    use egui::accesskit::Role;
    let mut h = harness_with(drawing_set());
    let ctx = h.ctx.clone();
    h.state_mut().set_option(&ctx, "panel", "layers").unwrap();
    h.run_steps(3);
    assert_eq!(shown(&h), [true; 5]);
    // Electrical, the trade Atlas quotes from, starts open; the copies of A-WALL are one row.
    h.get_by_role_and_label(Role::TreeItem, "E-POWR");
    h.get_by_label("5 layers, 4 after merging same-named ones");
    assert!(h.query_by_role_and_label(Role::TreeItem, "A-WALL").is_none(), "Architectural starts closed");

    click(&mut h, "Electrical focus");
    assert_eq!(shown(&h), [true, false, false, true, false], "the architectural layers go, the sheet stays");
    click(&mut h, "Show all");
    assert_eq!(shown(&h), [true; 5]);

    // "Only" on the Architectural group: its layers and the sheet.
    let only = h.get_all_by_label("Only this group").count();
    assert_eq!(only, 3, "Electrical, Architectural and the combined-file pages each have one");
    h.get_all_by_label("Only this group").nth(1).unwrap().click();
    h.run_steps(3);
    assert_eq!(shown(&h), [false, true, true, true, true]);
    click(&mut h, "Show all");

    // A search lists the matches on their own; "Hide these" hides every copy.
    let search = h.get_by_label("Search layers");
    search.focus();
    search.type_text("wall");
    h.run_steps(3);
    h.get_by_label("1 matching");
    click(&mut h, "Hide these");
    assert_eq!(shown(&h), [true, false, false, true, true]);

    let s = h.state();
    let doc = s.session.get(s.views[0].id).unwrap();
    assert!(!doc.dirty, "showing and hiding layers doesn't change the document");
    assert_eq!(doc.can_undo(), None, "nor is it an edit to undo");
}

/// By drawing, an xref's layers are a group of their own, apart from the drawing's.
#[test]
fn the_layers_panel_groups_by_drawing() {
    use egui::accesskit::Role;
    let mut h = harness_with(drawing_set());
    let ctx = h.ctx.clone();
    h.state_mut().set_option(&ctx, "panel", "layers").unwrap();
    h.run_steps(3);
    click(&mut h, "By drawing");
    h.get_by_role_and_label(Role::TreeItem, "This drawing");
    h.get_by_role_and_label(Role::TreeItem, "ARCH-BG").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::TreeItem, "A-DOOR");
    assert_eq!(shown(&h), [true; 5], "opening a group shows or hides nothing");
}
