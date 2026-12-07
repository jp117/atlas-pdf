<<<<<<< HEAD
//! Help ▸ Check for updates (issue #28): ask for the latest release and offer its download page.
//!
//! The desktop app supplies how to ask ([`PdfCraftApp::update_source`]), so this crate has no
//! network code; without a source (the web build, tests) the command opens the releases page.
//! PdfCraft never downloads or installs anything itself: the user downloads the new version.
//! It asks only when the user does: there is no check at start (the owner's decision).
//! Atlas fork: copies installed by Atlas PDF's Setup also check at start, and update themselves
//! (`atlas::updates`).

use std::sync::Arc;

use egui::{Align, Layout};

use crate::{PdfCraftApp, theme, widgets};

// Atlas fork: installed copies update themselves (`atlas::updates`).
#[cfg(not(target_arch = "wasm32"))]
pub use crate::atlas::updates::Updater;
=======
//! Help ▸ Check for updates and the check at start, through `craft_update`: the flow itself is its
//! `Updater`; this module feeds it the app's unsaved-work facts and carries out what it asks for,
//! and shows the outcome of a check in `UpdateCheckDialog` on the app's `DialogHost`.

// PLAN: `craft::update` needs the `update` feature of the craft facade in crates/ui-egui/Cargo.toml (pdf-hub-w1, L-206).
#[cfg(not(target_arch = "wasm32"))]
use craft::ui::dialog::DialogResult;
#[cfg(not(target_arch = "wasm32"))]
use craft::update::stack_dialogs::{CheckChoice, UpdateCheckDialog};
#[cfg(not(target_arch = "wasm32"))]
use craft::update::updater::{Action, Status};
>>>>>>> v0.23.2

/// Where every release is listed. Atlas fork: Atlas PDF's releases, never PdfCraft's.
pub const RELEASES_PAGE: &str = "https://github.com/jp117/atlas-pdf/releases";

/// The latest published release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// Its version tag, such as `v0.2.0`.
    pub version: String,
    /// Its page on [`RELEASES_PAGE`], where the downloads are.
    pub url: String,
}

<<<<<<< HEAD
/// Asks for the latest release (blocking; it runs on its own thread).
pub type UpdateSource = Arc<dyn Fn() -> Result<Release, String> + Send + Sync>;

/// Whether release `latest` (a tag such as `v0.2.0`) is newer than version `current` (`0.1.1`).
/// Pre-release and build suffixes are ignored; a version that doesn't parse is never newer.
pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!((parse(latest), parse(current)), (Some(l), Some(c)) if l > c)
}

fn parse(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let core = v.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let mut next = |required: bool| match parts.next() {
        Some(p) => p.parse::<u64>().ok(),
        None if required => None,
        None => Some(0),
    };
    let version = (next(true)?, next(false)?, next(false)?);
    parts.next().is_none().then_some(version)
}

/// Where a check is.
#[derive(Default)]
pub(crate) enum Check {
    #[default]
    Idle,
    #[cfg(not(target_arch = "wasm32"))]
    Running(std::sync::mpsc::Receiver<Result<Release, String>>),
    Done(Result<Release, String>),
}

#[derive(Default)]
pub(crate) struct Updates {
    pub(crate) check: Check,
    /// The Updates dialog is showing.
    pub(crate) open: bool,
}

// Atlas fork: PdfCraft's `craft_update` flow is left out, as it installs PdfCraft's releases. These
// stand in for the two calls the rest of the app makes into it.
impl Updates {
    /// Called from `on_exit`. Nothing waits for the exit here: Atlas's updater installs at close
    /// by itself (`atlas::updates`).
    pub(crate) fn exiting(&mut self) {}

    /// There is no startup prompt over the window; the Updates dialog (`open`) counts as a dialog.
    pub(crate) fn prompt_open(&self) -> bool {
        false
    }
}

impl PdfCraftApp {
    /// Help ▸ Check for updates: ask for the latest release and show the outcome.
=======
impl PdfCraftApp {
    /// Whether the app asks for a newer release on its first frame (off until the desktop app turns it on).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_startup_update_check(&mut self, on: bool) {
        self.startup_check = on;
    }

    /// Help ▸ Check for updates: ask for the latest release. The result dialog opens while the
    /// updater's status is not idle ([`Self::update_logic`]).
>>>>>>> v0.23.2
    pub fn check_for_updates(&mut self) {
        // Atlas fork: installed copies update themselves.
        #[cfg(not(target_arch = "wasm32"))]
        if crate::atlas::updates::check(self) {
            return;
        }
        let Some(source) = self.update_source.clone() else {
            self.open_url(RELEASES_PAGE);
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
<<<<<<< HEAD
        {
            self.updates.open = true;
            if matches!(self.updates.check, Check::Running(_)) {
                return;
            }
            let (tx, rx) = std::sync::mpsc::channel();
            let ctx = self.ctx.clone();
            std::thread::spawn(move || {
                // The receiver may be gone (the app quit): nothing to report to then.
                let _ = tx.send(source());
                if let Some(ctx) = ctx {
                    ctx.request_repaint();
                }
            });
            self.updates.check = Check::Running(rx);
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = source;
            self.open_url(RELEASES_PAGE);
        }
    }

    /// Pick up a finished check (each frame).
    pub(crate) fn poll_updates(&mut self) {
        // Atlas fork: the check at start and the background download.
        #[cfg(not(target_arch = "wasm32"))]
        crate::atlas::updates::poll(self);
        #[cfg(not(target_arch = "wasm32"))]
        if let Check::Running(rx) = &self.updates.check {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("the update check stopped unexpectedly".into()),
            };
            self.updates.check = Check::Done(result);
        }
    }
}

/// The Updates dialog.
pub(crate) fn dialog(app: &mut PdfCraftApp, ctx: &egui::Context) {
    // Atlas fork: the dialog for copies that update themselves.
    #[cfg(not(target_arch = "wasm32"))]
    crate::atlas::updates::dialog(app, ctx);
    if !app.updates.open {
        return;
    }
    let t = theme::Tokens::get(ctx);
    let current = env!("CARGO_PKG_VERSION");
    let mut close = false;
    let mut download: Option<String> = None;
    let modal = crate::widgets::show_modal(ctx, "updates", |ui| {
        ui.set_width(420.0);
        ui.horizontal(|ui| {
            ui.add(crate::icons::image("cloud", 22.0, t.accent));
            ui.label(egui::RichText::new(tl!("Check for updates")).font(theme::semibold(16.0)));
        });
        ui.add_space(8.0);
        match &app.updates.check {
            Check::Idle => {
                ui.label(tl!("No check has run yet."));
            }
            #[cfg(not(target_arch = "wasm32"))]
            Check::Running(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tl!("Checking for a newer version…"));
                });
            }
            Check::Done(Ok(r)) if is_newer(&r.version, current) => {
                let version = r.version.trim_start_matches(['v', 'V']);
                ui.label(egui::RichText::new(crate::i18n::fmt(tl!("PdfCraft {v} is available."), &[("v", version)])).strong());
                ui.label(
                    egui::RichText::new(crate::i18n::fmt(
                        tl!("You have version {c}. Download the new version from its release page."),
                        &[("c", current)],
                    ))
                    .color(t.text_muted),
                );
                download = Some(r.url.clone());
            }
            Check::Done(Ok(_)) => {
                ui.label(crate::i18n::fmt(tl!("PdfCraft {c} is up to date."), &[("c", current)]));
            }
            Check::Done(Err(e)) => {
                ui.label(crate::i18n::fmt(tl!("Couldn't check for updates: {e}"), &[("e", &e.to_string())]));
                ui.label(
                    egui::RichText::new(crate::i18n::fmt(
                        tl!("You have version {c}. All releases are listed at {page}."),
                        &[("c", current), ("page", RELEASES_PAGE)],
                    ))
                    .color(t.text_muted),
                );
            }
        }
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(tl!("Asks GitHub for the latest release. Nothing is downloaded or installed automatically."))
                .color(t.text_muted)
                .small(),
        );
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(url) = download.take() {
                let get = widgets::pill_button(ui, tl!("Download"), true).clicked();
                let later = widgets::pill_button(ui, tl!("Later"), false).clicked();
                close = get || later;
                download = get.then_some(url);
            } else if widgets::pill_button(ui, tl!("Close"), true).clicked() {
                close = true;
            }
        });
    });
    if modal.should_close() {
        close = true;
        download = None;
    }
    if close {
        app.updates.open = false;
        if let Some(url) = download {
            app.open_url(&url);
=======
        self.updater.check_now();
        #[cfg(target_arch = "wasm32")]
        self.open_url(RELEASES_PAGE);
    }

    /// One frame of the update flow, before the dialog host runs: starts the checks, drives the
    /// startup prompt, shows the result of a check and carries out what they ask for.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn update_logic(&mut self, ctx: &egui::Context) {
        self.updater.tick(ctx);
        // Settled on the first frame: a preference turned on later waits for the next start.
        if std::mem::take(&mut self.startup_check) && self.update_check_at_start {
            self.updater.check_at_start();
        }
        // Answer any closed check-result dialog before `show_update_check`, so dismissing or
        // restarting does not immediately reopen the dialog while `status` is still non-idle.
        let dirty: Vec<usize> = (0..self.views.len()).filter(|&i| self.has_unsaved_work(i)).collect();
        self.answer_update_check(ctx, dirty.is_empty());
        self.show_update_check(ctx);

        // The restart helper is scheduled before the app closes, so no update starts over unsaved work.
        let can_save = dirty.iter().all(|&i| self.saves_in_place(i));
        match self.updater.run_with_save(&mut self.dialogs, dirty.is_empty(), can_save) {
            Action::OpenUrl(url) => self.open_url(&url),
            Action::Close => {
                self.request_quit(ctx);
            }
            // `None`, and any later action this app doesn't know: nothing to do this frame.
            _ => {}
        }
        if self.updater.take_save_request() {
            let mut saved = true;
            for &i in &dirty {
                saved &= self.save_view(ctx, i, crate::editing::SaveTarget::InPlace);
            }
            if !saved {
                // The save path has told the user why.
                self.updater.save_stopped(None);
            }
        }
    }

    /// Without an updater the web build has nothing to run.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn update_logic(&mut self, _ctx: &egui::Context) {}

    /// Whether tab `index` saves in place without a question: it has a path that is no mail
    /// temporary copy and none read back from a recovery sidecar.
    #[cfg(not(target_arch = "wasm32"))]
    fn saves_in_place(&self, index: usize) -> bool {
        let Some(view) = self.views.get(index) else { return false };
        let path = self.session.get(view.id).and_then(|d| d.path.as_deref());
        path.is_some_and(|p| !craft::dialogs::save::is_mail_temp_copy(std::path::Path::new(p))) && !self.recovered_paths.contains(&view.id)
    }

    /// Keeps the check-result dialog on the host while the updater has something to report, and
    /// feeds it.
    #[cfg(not(target_arch = "wasm32"))]
    fn show_update_check(&mut self, ctx: &egui::Context) {
        if matches!(self.updater.status(), Status::Idle) {
            if self.dialogs.is_open::<UpdateCheckDialog>() {
                self.dialogs.cancel::<UpdateCheckDialog>(ctx);
                let _ = self.dialogs.take::<UpdateCheckDialog>();
            }
            return;
        }
        if !self.dialogs.is_open::<UpdateCheckDialog>() {
            self.dialogs.open(UpdateCheckDialog::new(env!("CARGO_PKG_VERSION")));
        }
        let (status, installing, message) = (self.updater.status().clone(), self.updater.is_installing(), self.updater.status_message());
        if let Some(dialog) = self.dialogs.get_mut::<UpdateCheckDialog>() {
            dialog.set_status(status);
            dialog.set_installing(installing);
            dialog.set_message(message);
        }
    }

    /// Carries out the answer to the check-result dialog. With unsaved changes Restart to Update
    /// dismisses the result and asks about them through the quit path; Cancel there leaves the
    /// update ready.
    #[cfg(not(target_arch = "wasm32"))]
    fn answer_update_check(&mut self, ctx: &egui::Context, clean: bool) {
        let choice = match self.dialogs.take::<UpdateCheckDialog>() {
            Some(DialogResult::Ok(choice)) => choice,
            // The dialog host sends Cancel when it closes a dialog from outside (for example,
            // Escape). Consume it as Close so the last non-idle status doesn't reopen it.
            Some(DialogResult::Cancel) => CheckChoice::Close,
            _ => return,
        };
        match choice {
            CheckChoice::Close => self.updater.dismiss_status(),
            CheckChoice::CheckNow | CheckChoice::CheckAgain => self.updater.check_now(),
            CheckChoice::Update => {
                self.updater.request_install(clean);
            }
            CheckChoice::Download => self.open_url(RELEASES_PAGE),
            CheckChoice::RestartToUpdate if clean => self.updater.restart_to_update(),
            CheckChoice::RestartToUpdate => {
                self.updater.dismiss_status();
                self.request_quit(ctx);
            }
            _ => {}
>>>>>>> v0.23.2
        }
    }
}
