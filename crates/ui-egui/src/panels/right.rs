use craft::ui::contract::BodyCx;

use super::bookmarks::BmAction;
use super::{Nav, PdfCraftApp, RightPanel};

/// What a side panel's body asked for. The post-pass of [`panel_body`] applies it, so one pass makes one edit.
#[derive(Default)]
pub(crate) struct PanelResult {
    /// Where the view goes.
    pub nav: Option<Nav>,
    /// One engine edit.
    pub edit: Option<pdfcraft_engine::Edit>,
    /// A bookmark action.
    pub bookmark: Option<BmAction>,
    /// The form field and widget whose properties open.
    pub field_properties: Option<(String, usize)>,
    /// An attachment and whether to open it instead of saving it.
    pub attachment: Option<(usize, bool)>,
    /// A layer and its new visibility.
    pub layer: Option<(usize, bool)>,
    /// A command to run, by id.
    pub command: Option<&'static str>,
}

/// Draw the body of side panel `panel` and apply its navigation, layer, bookmark or edit actions. The dock shows the
/// panel's tab, header and menu.
pub fn panel_body(app: &mut PdfCraftApp, ui: &mut egui::Ui, cx: &mut BodyCx<'_>, panel: RightPanel) {
    let ctx = ui.ctx().clone();
    let Some((index, id)) = app.active_ids() else { return };
<<<<<<< HEAD
    let Some(panel) = app.right else { return };
    // Atlas fork: the Takeoff panel draws its own header.
    if panel == RightPanel::Takeoff {
        crate::atlas::takeoff_side_panel(app, ui);
        return;
    }
    let mut nav: Option<Nav> = None;
    let mut close = false;
    let mut atlas_layers: Vec<((u32, u16), bool)> = Vec::new();
    let mut reset_layers = false;
    let mut attachment_action: Option<(usize, bool)> = None; // (index, open instead of save)
    let mut bm_action: Option<BmAction> = None;
    let mut bm_expand: Option<usize> = None;
    let mut panel_edit: Option<pdfcraft_engine::Edit> = None;
    let mut field_properties = None;
    let mut panel_command: Option<&'static str> = None;
=======
    // PLAN: the replies line of Comments and the "{n} pages selected" note of Pages are the first line of those
    // bodies (L-86): `comments_panel::show` (pdf-comments-w12) and `pages::body` (pdf-chrome-w14) draw them.
    let mut result = match panel {
        RightPanel::Bookmarks => super::bookmarks::body(app, ui),
        RightPanel::Pages => super::pages::body(app, ui),
        RightPanel::Layers => super::layers::show(app, ui),
        RightPanel::Attachments => super::attachments::show(app, ui, cx),
        RightPanel::Fields => super::fields::show(app, ui),
        RightPanel::Search => super::search_ui::show(app, ui),
        _ => PanelResult::default(),
    };
>>>>>>> v0.23.2
    let mut sig_action: Option<crate::sign_ui::PanelAction> = None;
    let mut a11y_action: Option<crate::a11y_ui::PanelAction> = None;
    let mut compare_action: Option<crate::compare_ui::PanelAction> = None;
    {
        let Some(doc) = app.session.get(id) else { return };
        let view = &mut app.views[index];
        let prefs = &app.comment_prefs;
        let sig_open = &mut app.sig_open;
        let a11y = &mut app.a11y;
        let tags_state = &mut app.tags_state;
        let compare = &app.compare;
        let comment_allowed = doc.allows_annotation();
<<<<<<< HEAD
        // A dialog or the palette owns the keyboard: the panel leaves Escape to it.
        let modal = app.dialog.is_some() || app.palette_open;
        egui::Frame::NONE
            .fill(t.panel)
            .inner_margin(egui::Margin { left: 14, right: 12, top: 12, bottom: 8 })
            .stroke(Stroke::new(1.0, t.divider))
            .show(ui, |ui| {
                let (title, count) = match panel {
                    RightPanel::Comments => ("Comments", Some(crate::comments_panel::count(info))),
                    RightPanel::Bookmarks => ("Bookmarks", None),
                    RightPanel::Pages => ("Pages", Some(info.pages.len())),
                    RightPanel::Fields => ("Fields", Some(info.fields.len())),
                    // Atlas fork: the grouped panel lists every layer, not only `/Order`'s.
                    RightPanel::Layers => ("Layers", Some(info.layers.len())),
                    RightPanel::Attachments => ("Attachments", Some(info.attachments.len())),
                    RightPanel::Signatures => ("Signatures", Some(doc.signatures.iter().filter(|s| s.signed).count())),
                    RightPanel::Accessibility => ("Accessibility Checker", None),
                    RightPanel::Tags => ("Tags", None),
                    RightPanel::Search => ("Search", None),
                    RightPanel::Compare => ("Compare", compare.as_ref().filter(|c| c.new == id).map(|c| c.result.changes.len())),
                    // Atlas fork: drawn above, by `atlas::takeoff_side_panel`.
                    RightPanel::Takeoff => ("Takeoff", None),
                };
                // Comments count like Acrobat (no replies); the replies go in small text below.
                let replies = if panel == RightPanel::Comments { crate::comments_panel::reply_count(info) } else { 0 };
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(tl!(title)).font(theme::semibold(15.5)));
                            if let Some(c) = count {
                                ui.label(egui::RichText::new(c.to_string()).font(theme::medium(13.0)).color(t.text_faint));
                            }
                        });
                        if replies > 0 {
                            let text = crate::i18n::trn(crate::i18n::current(), replies as u64, "{n} reply", "{n} replies");
                            ui.label(egui::RichText::new(text).font(theme::regular(11.0)).color(t.text_faint));
                        }
                    });
                    if panel == RightPanel::Pages && view.selected.len() > 1 {
                        let n = view.selected.len().to_string();
                        let picked = crate::i18n::fmt(tl!("{n} pages selected"), &[("n", &n)]);
                        ui.label(egui::RichText::new(picked).font(theme::medium(12.0)).color(t.accent_text));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icons::button(ui, "x", 26.0, false, tl!("Close")).clicked() {
                            close = true;
                        }
                        if panel == RightPanel::Pages
                            && let Some(c) = page_tools(ui, !modal && view.panel_drag.is_none() && bm_editable)
                        {
                            panel_command = Some(c);
                        }
                        // Right to left: close, "…", filter, search (Acrobat's order left to right).
                        if panel == RightPanel::Comments {
                            panel_command = crate::comments_panel::header_controls(ui, info, view, doc.comments_hidden());
                        }
                        if panel == RightPanel::Comments
                            && icons::button(ui, "search", 26.0, view.comments.search.is_some(), tl!("Search comments")).clicked()
                        {
                            view.comments.search = match view.comments.search {
                                Some(_) => None,
                                None => Some(String::new()),
                            };
                            view.comments.search_focus = true;
                        }
                        if panel == RightPanel::Bookmarks && (bm_editable || !info.outline.is_empty()) {
                            let more = icons::button(ui, "ellipsis", 26.0, false, tl!("Bookmark options"));
                            egui::Popup::menu(&more).show(|ui| {
                                ui.set_min_width(200.0);
                                if bm_editable && ui.button(tl!("New bookmarks from structure")).clicked() {
                                    bm_action = Some(BmAction::FromStructure);
                                    ui.close();
                                }
                                if bm_editable && ui.button(tl!("New bookmarks from text styles…")).clicked() {
                                    bm_action = Some(BmAction::FromTextStyles);
                                    ui.close();
                                }
                                if bm_editable && ui.add_enabled(bm_can_paste, egui::Button::new(tl!("Paste bookmarks"))).clicked() {
                                    bm_action = Some(BmAction::Paste { parent: Vec::new(), index: usize::MAX });
                                    ui.close();
                                }
                                if !info.outline.is_empty() {
                                    for (levels, label) in [
                                        (usize::MAX, tl!("Expand all bookmarks")),
                                        (1, tl!("Expand top-level bookmarks")),
                                        (0, tl!("Collapse all bookmarks")),
                                    ] {
                                        if ui.button(label).clicked() {
                                            bm_expand = Some(levels);
                                            ui.close();
                                        }
                                    }
                                }
                            });
                        }
                        if panel == RightPanel::Layers && !info.layers.is_empty() {
                            let more = icons::button(ui, "ellipsis", 26.0, false, tl!("Layer options"));
                            egui::Popup::menu(&more).show(|ui| {
                                ui.set_min_width(200.0);
                                if ui.button(tl!("Reset to Initial Visibility")).clicked() {
                                    reset_layers = true;
                                    ui.close();
                                }
                            });
                        }
                        let new_tip = crate::commands::command_tip(ui.ctx(), tl!("New bookmark ({key})"), "bookmark.add");
                        if panel == RightPanel::Bookmarks && bm_editable && icons::button(ui, "bookmark-plus", 26.0, false, &new_tip).clicked() {
                            bm_action = Some(BmAction::New);
                        }
                    });
                });
                ui.add_space(6.0);
                let search_id = egui::Id::unique(("bookmark_search", id.0));
                let mut bookmark_query = ui.data(|d| d.get_temp::<String>(search_id)).unwrap_or_default();
                if panel == RightPanel::Bookmarks && !info.outline.is_empty() {
                    ui.horizontal(|ui| {
                        const CLEAR: f32 = 26.0;
                        let label = ui.label(tl!("Search"));
                        let previous = bookmark_query.clone();
                        // The panel keeps whatever width its content used, so this row must fit
                        // exactly: any overflow would widen the panel again on every repaint.
                        let width = ui.available_width() - CLEAR - ui.spacing().item_spacing.x;
                        let response = ui.add(egui::TextEdit::singleline(&mut bookmark_query).desired_width(width)).labelled_by(label.id);
                        response.widget_info(|| {
                            let mut info = egui::WidgetInfo::text_edit(ui.is_enabled(), &previous, &bookmark_query, "");
                            info.label = Some(tl!("Search").to_string());
                            info
                        });
                        if icons::button(ui, "x", CLEAR, false, tl!("Clear")).clicked() {
                            bookmark_query.clear();
                        }
                    });
                    ui.data_mut(|d| d.insert_temp(search_id, bookmark_query.clone()));
                    ui.add_space(6.0);
=======
        match panel {
            RightPanel::Comments => {
                if let Some(e) = crate::comments_panel::show(ui, doc, view, prefs, comment_allowed, &mut result.nav) {
                    result.edit = Some(e);
>>>>>>> v0.23.2
                }
            }
            RightPanel::Signatures => {
                sig_action = crate::sign_ui::panel(ui, &doc.signatures, sig_open);
            }
            RightPanel::Accessibility => {
                a11y_action = crate::a11y_ui::panel(ui, a11y, id);
            }
            RightPanel::Tags => {
                let tags = tags_state.tags(doc);
                let content = tags_state.content(doc);
                let (page, edit) = crate::tags_ui::panel(ui, id, &tags, &content, tags_state, doc.allows_modification());
                if let Some(page) = page {
                    result.nav = Some(Nav::Page(page));
                }
<<<<<<< HEAD
                if panel == RightPanel::Pages {
                    let enabled = !modal && view.panel_drag.is_none();
                    thumbnail_size(ui, &t, view, enabled);
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match panel {
                    RightPanel::Comments => {
                        if let Some(e) = crate::comments_panel::show(ui, &t, doc, view, prefs, comment_allowed, &mut nav) {
                            panel_edit = Some(e);
                        }
                    }
                    RightPanel::Bookmarks => {
                        if info.outline.is_empty() {
                            empty(ui, &t, "bookmark", "This document has no bookmarks.");
                        }
                        let mut ctx = OutlineCtx {
                            nav: &mut nav,
                            action: &mut bm_action,
                            rename: &mut bm_rename,
                            editable: bm_editable,
                            can_paste: bm_can_paste,
                            current: view.current,
                            expand: bm_expand,
                            matches: &bookmark_matches,
                            searching: !bookmark_query.is_empty(),
                        };
                        if ctx.searching && bookmark_matches.is_empty() && !info.outline.is_empty() {
                            ui.label(tl!("No matches."));
                        }
                        for (i, item) in info.outline.iter().enumerate() {
                            outline_item(ui, &t, info, item, &[i], info.outline.len(), &mut ctx);
                        }
                        if info.outline_more {
                            ui.label(tl!("Some bookmarks are not shown here: the panel lists a limited number, nested a limited depth."));
                        }
                    }
                    RightPanel::Pages => pages(ui, &t, info, view, modal, keys, bm_editable, &mut nav),
                    RightPanel::Fields => {
                        field_properties = fields(
                            ui,
                            FieldsPanel {
                                theme: &t,
                                info,
                                form: doc.form.as_slice(),
                                preparing,
                                selection: &mut view.prepare,
                                nav: &mut nav,
                                edit: &mut panel_edit,
                            },
                        );
                    }
                    // Atlas fork: layers grouped by trade or drawing, with presets.
                    RightPanel::Layers => crate::atlas::layers_panel(ui, &t, id, info, &mut atlas_layers),
                    RightPanel::Signatures => {
                        sig_action = crate::sign_ui::panel(ui, &t, &doc.signatures, sig_expanded);
                    }
                    RightPanel::Accessibility => {
                        a11y_action = crate::a11y_ui::panel(ui, &t, a11y, id);
                    }
                    RightPanel::Tags => {
                        let tags = tags_state.tags(doc);
                        let content = tags_state.content(doc);
                        let (page, edit) = crate::tags_ui::panel(ui, &t, id, &tags, &content, tags_state, doc.allows_modification());
                        if let Some(page) = page {
                            nav = Some(Nav::Page(page));
                        }
                        panel_edit = edit;
                    }
                    RightPanel::Search => crate::search_ui::panel(ui, &t, view, info.pages.len()),
                    RightPanel::Compare => compare_action = crate::compare_ui::panel(ui, &t, compare, id),
                    RightPanel::Takeoff => {}
                    RightPanel::Attachments => {
                        let attachable = doc.allows_modification() && doc.read_only_reason.is_none();
                        if attachable {
                            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 6)).show(ui, |ui| {
                                if ui.add(egui::Button::new(tl!("Attach a file…"))).clicked() {
                                    panel_command = Some("edit.attach");
                                }
                            });
                        }
                        if info.attachments.is_empty() {
                            empty(ui, &t, "paperclip", "This document has no attachments.");
                        }
                        for (ai, a) in info.attachments.iter().enumerate() {
                            let is_pdf = a.name.to_lowercase().ends_with(".pdf");
                            // Only an attachment of the document itself can be deleted here.
                            let deletable = match &a.source {
                                pdfcraft_render::AttachmentSource::Document { key } if attachable => Some(key),
                                _ => None,
                            };
                            // The whole row answers a double-click and a right-click (#3466), below
                            // its buttons, which still take their own clicks.
                            let mut buttons: Vec<egui::Response> = Vec::new();
                            let row = ui.scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| {
                                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 6)).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.add(icons::image("paperclip", 16.0, t.icon));
                                        ui.vertical(|ui| {
                                            ui.set_width(ui.available_width() - 70.0);
                                            // Not selectable, so a click on the name or the details reaches the row.
                                            ui.add(
                                                egui::Label::new(egui::RichText::new(&a.name).font(theme::medium(13.0))).truncate().selectable(false),
                                            );
                                            let mut meta = a.size.map(human_size).unwrap_or_default();
                                            if let pdfcraft_render::AttachmentSource::Annotation { page, .. } = a.source {
                                                let on_page = crate::i18n::fmt(
                                                    tl!("on page {label}"),
                                                    &[("label", info.pages.get(page).map(|p| p.label.as_str()).unwrap_or("?"))],
                                                );
                                                meta = format!("{meta}  ·  {on_page}");
                                            }
                                            if let Some(d) = &a.description {
                                                meta = format!("{meta}  ·  {d}");
                                            }
                                            ui.add(
                                                egui::Label::new(egui::RichText::new(meta).color(t.text_faint).small()).truncate().selectable(false),
                                            );
                                        });
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let save = icons::button(ui, "file-down", 28.0, false, tl!("Save attachment…"));
                                            if save.clicked() {
                                                attachment_action = Some((ai, false));
                                            }
                                            buttons.push(save);
                                            if is_pdf {
                                                let open = icons::button(ui, "file-input", 28.0, false, tl!("Open in a new tab"));
                                                if open.clicked() {
                                                    attachment_action = Some((ai, true));
                                                }
                                                buttons.push(open);
                                            }
                                            if let Some(key) = deletable {
                                                let delete = icons::button(ui, "trash-2", 28.0, false, tl!("Delete attachment"));
                                                if delete.clicked() {
                                                    panel_edit = Some(pdfcraft_engine::Edit::DeleteAttachment { key: key.clone() });
                                                }
                                                buttons.push(delete);
                                            }
                                        });
                                    });
                                })
                            });
                            // A double-click opens a PDF in a new tab, as Acrobat opens an attachment;
                            // any other file is saved, since PdfCraft opens only PDFs.
                            if row.response.double_clicked() {
                                attachment_action = Some((ai, is_pdf));
                            }
                            // A right-click on one of the row's buttons is a right-click on the row:
                            // the union keeps the row's id, so it is one menu either way.
                            let menu = buttons.into_iter().fold(row.response.clone(), |row, button| row | button);
                            menu.context_menu(|ui| {
                                if is_pdf && ui.button(tl!("Open in a new tab")).clicked() {
                                    attachment_action = Some((ai, true));
                                    ui.close();
                                }
                                if ui.button(tl!("Save attachment…")).clicked() {
                                    attachment_action = Some((ai, false));
                                    ui.close();
                                }
                                if let Some(key) = deletable
                                    && ui.button(tl!("Edit description")).clicked()
                                {
                                    app.attachment_description_draft = Some((
                                        id,
                                        doc.edit_generation(),
                                        key.clone(),
                                        a.name.clone(),
                                        a.description.clone().unwrap_or_default(),
                                        a.has_description,
                                    ));
                                    app.dialog = Some(crate::Dialog::AttachmentDescription);
                                    ui.close();
                                }
                                if let Some(key) = deletable
                                    && ui.button(tl!("Delete attachment")).clicked()
                                {
                                    panel_edit = Some(pdfcraft_engine::Edit::DeleteAttachment { key: key.clone() });
                                    ui.close();
                                }
                            });
                        }
                    }
                });
            });
=======
                result.edit = edit;
            }
            RightPanel::Compare => compare_action = crate::compare_ui::panel(ui, compare, id),
            _ => {}
        }
>>>>>>> v0.23.2
    }
    if let Some(e) = result.edit {
        app.apply_edit(ui.ctx(), e);
    }
    if let Some((name, widget)) = result.field_properties {
        crate::prepare::dialog::open(app, &name, widget, crate::prepare::FieldTab::General);
    }
    if let Some(a) = a11y_action {
        app.a11y_action(&ctx, index, a);
    }
    if let Some(a) = compare_action {
        app.compare_action(ui.ctx(), index, a);
    }
    match sig_action {
        Some(crate::sign_ui::PanelAction::Validate) => app.run_command(&ctx, "sign.validate"),
        Some(crate::sign_ui::PanelAction::GoTo(p)) => app.views[index].go_to_page(p),
        Some(crate::sign_ui::PanelAction::Trust(c)) => app.trust_certificate(*c),
        Some(crate::sign_ui::PanelAction::ViewCertificate(chain)) => crate::sign_ui::cert_viewer::open(app, chain),
        Some(crate::sign_ui::PanelAction::ViewSigned { len, revision }) => app.view_signed_version(len, revision),
        Some(crate::sign_ui::PanelAction::Sign(field)) => {
            let page = app.views[index].current();
            app.start_signing(&ctx, page, None, Some(field), None);
        }
        Some(crate::sign_ui::PanelAction::ExportCertificate(c)) => {
            app.export_certificate(&c);
        }
        None => {}
    }
    if let Some((p, i)) = app.views.get_mut(index).and_then(|v| v.session.comments.default_request.take()) {
        app.make_comment_default(p, i);
    }
    if let Some((p, i, open)) = app.views.get_mut(index).and_then(|v| v.session.comments.attachment_request.take()) {
        app.comment_attachment_action(ui.ctx(), id, p, i, open);
    }
    if let Some((p, i)) = app.views.get_mut(index).and_then(|v| v.session.comments.props_request.take()) {
        app.open_comment_props(&ctx, p, i);
    }
    if let Some(text) = app.views.get_mut(index).and_then(|v| v.session.comments.copy_text_request.take()) {
        app.put_text(&text);
    }
    if let Some(command) = result.command {
        app.run_command(&ctx, command);
    }
<<<<<<< HEAD
    crate::atlas::apply_layers(app, index, id, &atlas_layers);
    if reset_layers && app.session.reset_layers(id) {
        app.views[index].invalidate_content();
    }
    match nav {
=======
    if let Some(a) = result.bookmark {
        app.bookmark_action(ui.ctx(), a);
    }
    if let Some((ai, open)) = result.attachment {
        app.attachment_action(ui.ctx(), id, ai, open);
    }
    if let Some((layer, visible)) = result.layer
        && app.session.set_layer_visible(id, layer, visible)
    {
        app.views[index].invalidate_content();
    }
    match result.nav {
>>>>>>> v0.23.2
        Some(Nav::Page(p)) => app.views[index].go_to_page(p),
        Some(Nav::Dest(p, dest)) => match app.session.get(id) {
            Some(doc) => app.views[index].go_to_dest(p, dest, &doc.info),
            None => app.views[index].go_to_page(p),
        },
        Some(Nav::Action(target)) => {
            if let Some((source, file, destination)) = crate::canvas::follow_link(app, index, Some(target)) {
                app.open_remote_link(source, file, destination);
            }
        }
        Some(Nav::Flash(p, r)) => {
            let v = &mut app.views[index];
            if let Some(doc) = app.session.get(id) {
                v.reveal_rect(p, r, &doc.info);
            } else {
                v.go_to_page(p);
            }
            v.session.flash = Some((p, r, 0.0));
        }
        None => {}
    }
}
