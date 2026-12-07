use super::PdfCraftApp;

use craft::ui::runtime::frame::FrameInput;
use craft::ui::shell::embed;

impl PdfCraftApp {
    /// The app's part of [`eframe::App::raw_input_hook`], before egui reads the frame's input:
    /// the runtime hands over what it gathered since the last frame (the commands fired) and takes this frame's root values,
    /// command states and host. eframe calls the hook once per frame, before the first pass, so
    /// a second pass of the same frame runs on what this call set and fires nothing twice.
    pub(super) fn prepare_raw_input(&mut self, ctx: &egui::Context, _raw: &mut egui::RawInput) {
        // Preferences and the control channel only change `title_bar_choice`; the window follows on the
        // next frame. Asking the policy again when nothing changed would re-read the platform each frame.
        if self.applied_title_bar != Some(self.title_bar_choice) {
            self.applied_title_bar = Some(self.title_bar_choice);
            self.set_title_bar_choice(ctx, self.title_bar_choice);
        }
        self.control_before_input(ctx);
        embed::before_input(ctx, |output| {
            for fired in &output.fired {
                self.run_fired(ctx, fired);
            }
            for declined in &output.declined {
                self.run_declined(declined);
            }
<<<<<<< HEAD
        }
        let kind = self.theme_preference.resolve(system, ThemeKind::Light);
        if kind != self.theme {
            self.theme = kind;
            theme::apply(ctx, kind);
        }
    }
}

/// Root-level panel salts whose 0.36 persisted state key changed in 0.37.
///
/// The shared rail and side panes now own their state. The legacy `rail` and
/// `read_right_panel` entries are inert; the former `rail-nav` footer is no longer migrated.
const PANEL_SALTS: [&str; 4] = ["tab_strip", "mode_bar", "rail", "read_right_panel"];

/// Copy persisted 0.36 panel sizes to 0.37's parent-scope key, once, before the first panel.
///
/// 0.36 stored [`egui::PanelState`] under the panel's own `Id::unique(salt)`; 0.37 derives it
/// from the parent `Ui`'s scope plus an `IdSalt`. A missing copy would reset a width the user
/// chose. The old entry is left untouched, so rolling back to 0.36 still finds it.
pub(super) fn migrate_panel_state(ui: &egui::Ui) {
    if ui.ctx().viewport_id() != egui::ViewportId::ROOT {
        return;
    }
    for salt in PANEL_SALTS {
        migrate_panel_state_from(ui, salt);
    }
}

/// Copy one 0.36 panel's state to the key derived from this exact parent `Ui`.
///
/// The parent must be the `Ui` the panel is shown in (for a nested panel, the panel's content
/// `Ui`), because 0.37's key includes that `Ui`'s scope.
pub(crate) fn migrate_panel_state_from(ui: &egui::Ui, salt: &str) {
    let old = egui::Id::unique(salt);
    let new = ui.scope_id().with_salt(egui::IdSalt::new(salt));
    if old == new || egui::PanelState::load(ui.ctx(), new).is_some() {
        return;
    }
    if let Some(state) = egui::PanelState::load(ui.ctx(), old) {
        ui.ctx().data_mut(|data| data.insert_persisted(new, state));
        log::debug!("migrated panel {salt} state {:?}", state.size());
    }
}

impl PdfCraftApp {
    /// The parts of [`eframe::App::raw_input_hook`] that must run before egui's input hooks:
    /// publish this pass's input-target generation to the control plugin, and hand the wheel
    /// input to the reduced-motion reader.
    ///
    /// A test host that drives the app without eframe's raw hook can call this first, so its
    /// frame ordering matches production instead of hiding focus-change bugs.
    #[doc(hidden)]
    pub fn prepare_raw_input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // The control plugin's input hook runs next: give it this pass's input generation.
        if let Some(control) = &self.control {
            control.set_epoch(self.input_epoch());
        }
        // Before egui reads this frame's wheel input.
        self.scroll_speed.apply(ctx, raw);
        // The native menu's key equivalents.
        if let Some(native) = self.native_menu.as_mut() {
            native.raw_input(raw);
        }
    }
}

impl PdfCraftApp {
    pub(crate) fn finish_render_frame(&mut self, ctx: &egui::Context) {
        // A whole-document copy is finished in the window it was made in, which has the focus.
        if self.current_window == self.focused_window {
            self.finish_document_copy(ctx);
        }
        // The Combine grid's thumbnails, whichever tab of the main window shows (renders under
        // way still finish).
        if self.current_window == crate::windows::WindowId::ROOT {
            self.combine_thumbs_frame(ctx);
        }
        // Retire hidden documents before admitting the visible documents' textures, so the
        // three cache limits apply to the application, regardless of how many tabs are open.
        // On screen: the active tab, the comparison's old file side by side with it, and what
        // split view's other pane shows.
        let shown = self.views_on_screen();
        let shown_docs: std::collections::HashSet<DocId> = shown.iter().filter_map(|&i| self.views.get(i)).map(|v| v.id).collect();
        for (i, view) in self.views.iter_mut().enumerate() {
            if shown.contains(&i) {
                continue;
            }
            if shown_docs.contains(&view.id) {
                // Another tab of this document is on screen, and renders through its pool.
                view.release_rasters();
            } else if let Some(doc) = self.session.get(view.id) {
                view.suspend_rendering(&doc.renderer);
            }
        }
        // Each document on screen once: two views of it (split view) share its render pool.
        let mut done = std::collections::HashSet::new();
        for &i in &shown {
            let Some(id) = self.views.get(i).map(|v| v.id) else { continue };
            if !done.insert(id) {
                continue;
            }
            let Some(doc) = self.session.get(id) else { continue };
            let group: Vec<usize> = shown.iter().copied().filter(|&k| self.views.get(k).is_some_and(|v| v.id == id)).collect();
            match group.as_slice() {
                [only] => {
                    if let Some(view) = self.views.get_mut(*only) {
                        view.finish_render_frame(ctx, &doc.info, &doc.renderer);
                    }
                }
                _ => DocView::finish_shared_render_frame(ctx, &doc.info, &doc.renderer, &mut self.views, &group),
            }
        }
    }
}

#[cfg(test)]
mod panel_migration_tests {
    use super::*;

    fn state(width: f32) -> egui::PanelState {
        egui::PanelState { outer_rect: egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(width, 900.0)) }
    }

    /// 0.36 stored a panel's persisted size under `Id::unique(salt)`. 0.37 derives the key from
    /// the root `Ui`'s scope; the upgrade must carry the chosen width over, not reset it.
    #[test]
    fn upgrade_from_036_panel_memory_keeps_width() {
        let ctx = egui::Context::default();
        let old = egui::Id::unique("rail");
        ctx.data_mut(|d| d.insert_persisted(old, state(287.0)));
        let mut migrated = None;
        let mut new_id = None;
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            migrate_panel_state(ui);
            new_id = Some(ui.scope_id().with_salt(egui::IdSalt::new("rail")));
            migrated = egui::PanelState::load(ui.ctx(), new_id.expect("an id"));
=======
            self.sync_host_locale();
            let commands = crate::commands::catalog::command_input(self, ctx);
            FrameInput::new(self.root_env(ctx)).commands(commands).host(self.host.clone())
>>>>>>> v0.23.2
        });
        self.last_frame_active = self.active_ids().map(|(_, id)| id);
    }

    fn sync_host_locale(&mut self) {
        let Some(catalogs) = self.host.i18n() else { return };
        let language = crate::i18n::Lang::from_pref(&self.language);
        let date_language = self.session.date_language().unwrap_or(language.code());
        if self.host_date_language.as_deref() != Some(date_language) {
            catalogs.set_dates(craft_i18n::DateFormat::new(&craft_i18n::Region::from_tag(date_language)));
            self.host_date_language = Some(date_language.to_string());
        }
        let lang = catalogs.from_code(language.code()).unwrap_or(craft_i18n::Lang::EN);
        if self.host.lang() != lang {
            self.host = std::sync::Arc::new(self.host.with_lang(lang));
        }
    }
}
