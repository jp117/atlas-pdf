//! Help ▸ Check for updates, from Atlas PDF's own releases.
//!
//! The desktop app supplies how to ask ([`PdfCraftApp::update_source`]: GitHub's latest Atlas PDF
//! release) and, for copies its Setup installed (Windows Setup, the Linux AppImage), an [`Updater`]
//! (Velopack), so this crate has no network or install code.
//!
//! - An installed copy checks at start (Preferences permitting), downloads a newer release in the
//!   background and installs it when the app closes, or at once with Restart now.
//! - Any other copy asks only when the user does, then offers the release page to download from.
//! - Without either (the web build, tests) Help ▸ Check for updates opens the releases page.
//!
//! The outcome shows in [`UpdatesDialog`] on the app's dialog host.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use craft::theme::variant::Tone;
use craft::ui::buttons::Link;
use craft::ui::contract::{Bind, Show as _, ShowContainer as _};
use craft::ui::dialog::{Dialog, DialogId, DialogOutput, DialogResult, DialogStack, StackDialog, dialog_id};
use craft::ui::display::{Shade, Spinner, Text};
use craft::ui::layout_components::{Row, Stack};
use craft::ui::notices::Notice;
use craft::ui::sections::{DialogRole, FooterButton};
use pdfcraft_atlas::brand::APP_NAME;

use crate::PdfCraftApp;
use crate::updates::RELEASES_PAGE;

/// The version this copy is.
const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// The latest published release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// Its version tag, such as `v0.2.0`.
    pub version: String,
    /// Its page on [`RELEASES_PAGE`], where the downloads are.
    pub url: String,
}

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

/// Finds, downloads and installs a newer release. Every method that blocks runs on its own thread.
pub trait Updater: Send + Sync {
    /// The newer release's version, or `None` when this copy is up to date. Blocking.
    fn check(&self) -> Result<Option<String>, String>;
    /// Download the release the last [`Self::check`] found, so it installs when the app closes.
    /// Blocking.
    fn download(&self) -> Result<(), String>;
    /// Whether the app opens again once the update has installed.
    fn reopen_after_install(&self, reopen: bool);
}

/// Where an update is.
#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    /// Asking for the latest release: the newer one, or `None` when this copy is up to date.
    Checking(Receiver<Result<Option<Release>, String>>),
    UpToDate,
    /// A newer release to download from its page (a copy without an updater).
    Available(Release),
    /// Downloading this release.
    Downloading(Release, Receiver<Result<(), String>>),
    /// This release installs when the app closes.
    Ready(Release),
    Failed(String),
}

#[derive(Default)]
pub(crate) struct UpdateState {
    updater: Option<Arc<dyn Updater>>,
    stage: Stage,
    /// The check at start has been settled (run, or not wanted).
    started: bool,
    /// The user asked (Help ▸ Check for updates): the dialog is showing.
    open: bool,
}

impl PdfCraftApp {
    /// Update this copy through `updater`: check at start, download in the background, install
    /// at close. The desktop app sets it for installed copies only.
    pub fn set_updater(&mut self, updater: Arc<dyn Updater>) {
        self.atlas.updates.updater = Some(updater);
    }
}

/// Help ▸ Check for updates. Without an updater or a source, the releases page opens instead.
pub(crate) fn check_for_updates(app: &mut PdfCraftApp) {
    if app.atlas.updates.updater.is_none() && app.update_source.is_none() {
        app.open_url(RELEASES_PAGE);
        return;
    }
    let updates = &mut app.atlas.updates;
    updates.open = true;
    // The user's check counts as the one at start.
    updates.started = true;
    // A check or download under way, or a downloaded release, shows as it is.
    if !matches!(updates.stage, Stage::Checking(_) | Stage::Downloading(..) | Stage::Ready(_)) {
        start_check(app);
    }
}

/// One frame: the check at start, the finished jobs, then the dialog's answer and the dialog.
pub(crate) fn logic(app: &mut PdfCraftApp, ctx: &egui::Context) {
    poll(app);
    // Answered before it is shown again, so a closed dialog isn't reopened at once.
    answer(app, ctx);
    show(app);
}

/// The check at start (installed copies only), then pick up a finished check or download.
fn poll(app: &mut PdfCraftApp) {
    if !app.atlas.updates.started {
        app.atlas.updates.started = true;
        // Settled on the first frame: Preferences can turn the check at start off, and Help ▸
        // Check for updates still asks.
        if app.atlas.updates.updater.is_some() && app.update_check_at_start {
            start_check(app);
        }
    }
    let checked = match &app.atlas.updates.stage {
        Stage::Checking(rx) => received(rx),
        _ => None,
    };
    match checked {
        None => {}
        Some(Ok(Some(release))) if app.atlas.updates.updater.is_some() => start_download(app, release),
        Some(Ok(Some(release))) => app.atlas.updates.stage = Stage::Available(release),
        Some(Ok(None)) => app.atlas.updates.stage = Stage::UpToDate,
        Some(Err(e)) => fail(app, e),
    }
    let downloaded = match &app.atlas.updates.stage {
        Stage::Downloading(release, rx) => received(rx).map(|r| r.map(|()| release.clone())),
        _ => None,
    };
    match downloaded {
        None => {}
        Some(Ok(release)) => {
            // Said once, quietly: the dialog says it too when it is open.
            if !app.atlas.updates.open {
                app.notify(format!("{APP_NAME} {} is ready. It installs when you close {APP_NAME}.", bare(&release.version)));
            }
            app.atlas.updates.stage = Stage::Ready(release);
        }
        Some(Err(e)) => fail(app, e),
    }
}

/// A finished job's answer; `None` while it runs.
fn received<T>(rx: &Receiver<Result<T, String>>) -> Option<Result<T, String>> {
    match rx.try_recv() {
        Ok(r) => Some(r),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err("the update stopped unexpectedly".into())),
    }
}

/// The check at start fails quietly (offline, no release yet): only the log and the dialog say so.
fn fail(app: &mut PdfCraftApp, error: String) {
    log::warn!("update: {error}");
    app.atlas.updates.stage = Stage::Failed(error);
}

/// Run `job` on its own thread; its answer arrives on the receiver, and the app is woken for it.
fn spawn<T: Send + 'static>(app: &PdfCraftApp, job: impl FnOnce() -> Result<T, String> + Send + 'static) -> Receiver<Result<T, String>> {
    let wake = app.wake.clone();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // The receiver may be gone (the app quit): nothing to report to then.
        let _ = tx.send(job());
        wake.wake();
    });
    rx
}

/// Ask the updater, or else the release source, for a newer release.
fn start_check(app: &mut PdfCraftApp) {
    let rx = if let Some(updater) = app.atlas.updates.updater.clone() {
        // Velopack's feed names a version, not a page: the releases page lists it.
        spawn(app, move || updater.check().map(|found| found.map(|version| Release { version, url: RELEASES_PAGE.to_owned() })))
    } else if let Some(source) = app.update_source.clone() {
        spawn(app, move || source().map(|release| is_newer(&release.version, CURRENT).then_some(release)))
    } else {
        return;
    };
    app.atlas.updates.stage = Stage::Checking(rx);
}

fn start_download(app: &mut PdfCraftApp, release: Release) {
    let Some(updater) = app.atlas.updates.updater.clone() else { return };
    let rx = spawn(app, move || updater.download());
    app.atlas.updates.stage = Stage::Downloading(release, rx);
}

/// `v0.8.0` as `0.8.0`.
fn bare(version: &str) -> &str {
    version.trim_start_matches(['v', 'V'])
}

/// What the dialog shows: the update's stage, as plain values.
#[derive(Clone, Debug, PartialEq, Eq)]
enum View {
    Checking,
    Downloading(String),
    Ready(String),
    Available(Release),
    UpToDate,
    Failed(String),
}

impl View {
    fn of(updates: &UpdateState) -> View {
        match &updates.stage {
            Stage::Idle | Stage::Checking(_) => View::Checking,
            Stage::Downloading(release, _) => View::Downloading(release.version.clone()),
            Stage::Ready(release) => View::Ready(release.version.clone()),
            Stage::Available(release) => View::Available(release.clone()),
            Stage::UpToDate => View::UpToDate,
            Stage::Failed(error) => View::Failed(error.clone()),
        }
    }
}

/// What the user chose in the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    /// Close, Later, Escape or the close action.
    Close,
    /// Install the downloaded release now: the app closes, asking about unsaved work first.
    RestartNow,
    /// Open the release's page.
    Download(String),
}

/// The Updates dialog: a spinner while checking or downloading, then the outcome with Restart now
/// (a downloaded release), Download (a newer release elsewhere) or Close.
pub(crate) struct UpdatesDialog {
    id: DialogId,
    view: View,
    /// Whether this copy updates itself (the note under the outcome says how).
    installed: bool,
    open: bool,
}

impl UpdatesDialog {
    fn new(view: View, installed: bool) -> Self {
        UpdatesDialog { id: dialog_id("atlas.updates"), view, installed, open: true }
    }

    /// The buttons the current view offers, with what each one answers. The first is the default.
    fn offered(&self) -> Vec<(&'static str, DialogRole, Choice)> {
        match &self.view {
            View::Ready(_) => vec![("Restart now", DialogRole::Accept, Choice::RestartNow), ("Later", DialogRole::Cancel, Choice::Close)],
            View::Available(release) => {
                vec![("Download", DialogRole::Accept, Choice::Download(release.url.clone())), ("Later", DialogRole::Cancel, Choice::Close)]
            }
            _ => vec![("Close", DialogRole::Accept, Choice::Close)],
        }
    }

    /// Shows one pass; the choices are the buttons' answers, in the order of the dialog's `picked`.
    fn present(&mut self, ui: &mut egui::Ui) -> (DialogOutput, Vec<Choice>) {
        let offered = self.offered();
        let buttons: Vec<FooterButton> = offered.iter().map(|(label, role, _)| FooterButton::new(*label, *role)).collect();
        let choices = offered.into_iter().map(|(_, _, choice)| choice).collect();
        let (view, installed) = (&self.view, self.installed);
        let shown =
            Dialog::prompt("Check for updates").buttons(buttons).close_on_enter(true).opened(Bind::bound(&mut self.open)).show(ui, |ui, _| {
                Stack::new().show(ui, |ui, _| {
                    match view {
                        View::Checking => busy(ui, "Checking for a newer version…".to_owned()),
                        View::Downloading(version) => busy(ui, format!("Downloading {APP_NAME} {}…", bare(version))),
                        View::Ready(version) => {
                            Text::new(format!("{APP_NAME} {} is ready.", bare(version))).show(ui);
                            let note = format!(
                                "You have version {CURRENT}. The new version installs when you close {APP_NAME}, or restart now to install it."
                            );
                            Text::new(note).shade(Shade::Muted).show(ui);
                        }
                        View::Available(release) => {
                            Text::new(format!("{APP_NAME} {} is available.", bare(&release.version))).show(ui);
                            Text::new(format!("You have version {CURRENT}. Download the new version from its release page."))
                                .shade(Shade::Muted)
                                .show(ui);
                        }
                        View::UpToDate => {
                            Text::new(format!("{APP_NAME} {CURRENT} is up to date.")).show(ui);
                        }
                        View::Failed(error) => {
                            let what = if installed { "Couldn't update" } else { "Couldn't check for updates" };
                            Notice::new(Tone::Bad, format!("{what}: {error}")).show(ui);
                            Row::new().wrap(true).show(ui, |ui, _| {
                                Text::new(format!("You have version {CURRENT}. All releases are listed at")).shade(Shade::Muted).show(ui);
                                Link::new(RELEASES_PAGE).url(RELEASES_PAGE).show(ui);
                            });
                        }
                    }
                    if !installed {
                        Text::new("Asks GitHub for the latest release. Nothing is downloaded or installed automatically.")
                            .shade(Shade::Muted)
                            .show(ui);
                    }
                });
            });
        (shown.output, choices)
    }
}

/// The spinner with what is under way.
fn busy(ui: &mut egui::Ui, label: String) {
    Row::new().show(ui, |ui, _| {
        Spinner::new().show(ui);
        Text::new(label.clone()).show(ui);
    });
}

impl StackDialog for UpdatesDialog {
    type Result = Choice;

    fn id(&self) -> DialogId {
        self.id
    }

    fn show(&mut self, ui: &mut egui::Ui, _: &DialogStack) -> Option<DialogResult<Choice>> {
        let (output, choices) = self.present(ui);
        output.closed?;
        Some(DialogResult::Ok(output.picked.and_then(|at| choices.get(at).cloned()).unwrap_or(Choice::Close)))
    }
}

/// Keeps the dialog on the host while the user's check is open, showing the update's stage.
fn show(app: &mut PdfCraftApp) {
    if !app.atlas.updates.open {
        return;
    }
    let view = View::of(&app.atlas.updates);
    let installed = app.atlas.updates.updater.is_some();
    match app.dialogs.get_mut::<UpdatesDialog>() {
        Some(dialog) => {
            dialog.view = view;
            dialog.installed = installed;
        }
        None => {
            app.dialogs.open(UpdatesDialog::new(view, installed));
        }
    }
}

/// Carries out the answer of a closed dialog.
fn answer(app: &mut PdfCraftApp, ctx: &egui::Context) {
    let choice = match app.dialogs.take::<UpdatesDialog>() {
        Some(DialogResult::Ok(choice)) => choice,
        // The host cancels a dialog it closes from outside.
        Some(DialogResult::Cancel) => Choice::Close,
        _ => return,
    };
    app.atlas.updates.open = false;
    match choice {
        Choice::Close => {}
        Choice::Download(url) => app.open_url(&url),
        Choice::RestartNow => {
            if let Some(updater) = &app.atlas.updates.updater {
                updater.reopen_after_install(true);
            }
            // The usual quit: unsaved documents are asked about first.
            app.request_quit(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft::ui::notices::PostedNotice;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    struct Fake {
        check: Result<Option<String>, String>,
        checks: AtomicUsize,
        downloads: AtomicUsize,
        reopen: AtomicBool,
        download: Mutex<Result<(), String>>,
    }

    impl Fake {
        fn new(check: Result<Option<String>, String>) -> Arc<Self> {
            Arc::new(Fake {
                check,
                checks: AtomicUsize::new(0),
                downloads: AtomicUsize::new(0),
                reopen: AtomicBool::new(false),
                download: Mutex::new(Ok(())),
            })
        }
    }

    impl Updater for Fake {
        fn check(&self) -> Result<Option<String>, String> {
            self.checks.fetch_add(1, Ordering::SeqCst);
            self.check.clone()
        }
        fn download(&self) -> Result<(), String> {
            self.downloads.fetch_add(1, Ordering::SeqCst);
            self.download.lock().map_err(|e| e.to_string())?.clone()
        }
        fn reopen_after_install(&self, reopen: bool) {
            self.reopen.store(reopen, Ordering::SeqCst);
        }
    }

    /// Run frames until the background jobs have settled.
    fn settle(app: &mut PdfCraftApp) {
        let ctx = egui::Context::default();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            // Through the upstream hook, as each frame does.
            app.update_logic(&ctx);
            if !matches!(app.atlas.updates.stage, Stage::Checking(_) | Stage::Downloading(..)) || Instant::now() > deadline {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_newer_release_downloads_at_start_and_says_so_once() {
        let fake = Fake::new(Ok(Some("v99.0.0".into())));
        let mut app = PdfCraftApp::for_unit_tests();
        app.set_updater(fake.clone());
        settle(&mut app);
        assert!(matches!(&app.atlas.updates.stage, Stage::Ready(r) if r.version == "v99.0.0"));
        assert_eq!((fake.checks.load(Ordering::SeqCst), fake.downloads.load(Ordering::SeqCst)), (1, 1));
        assert_eq!(app.posted_notices, [PostedNotice::new("Atlas PDF 99.0.0 is ready. It installs when you close Atlas PDF.")]);
        assert!(!app.dialogs.is_open::<UpdatesDialog>(), "the check at start opens no dialog");
        // Later frames neither check nor download again.
        app.posted_notices.clear();
        settle(&mut app);
        assert_eq!((fake.checks.load(Ordering::SeqCst), fake.downloads.load(Ordering::SeqCst)), (1, 1));
        assert!(app.posted_notices.is_empty());
    }

    #[test]
    fn up_to_date_and_failed_checks_at_start_stay_quiet() {
        for answer in [Ok(None), Err("offline".to_string())] {
            let fake = Fake::new(answer);
            let mut app = PdfCraftApp::for_unit_tests();
            app.set_updater(fake.clone());
            settle(&mut app);
            assert!(matches!(app.atlas.updates.stage, Stage::UpToDate | Stage::Failed(_)));
            assert_eq!(fake.downloads.load(Ordering::SeqCst), 0);
            assert!(app.posted_notices.is_empty() && !app.atlas.updates.open, "nothing interrupts the user");
            assert!(!app.dialogs.is_open::<UpdatesDialog>());
        }
    }

    #[test]
    fn a_failed_download_is_reported_in_the_dialog_not_as_ready() {
        let fake = Fake::new(Ok(Some("v99.0.0".into())));
        *fake.download.lock().unwrap() = Err("disk full".into());
        let mut app = PdfCraftApp::for_unit_tests();
        app.set_updater(fake.clone());
        settle(&mut app);
        assert!(matches!(&app.atlas.updates.stage, Stage::Failed(e) if e == "disk full"));
        assert!(app.posted_notices.is_empty());
        // Asking again retries.
        *fake.download.lock().unwrap() = Ok(());
        app.check_for_updates();
        settle(&mut app);
        assert!(matches!(app.atlas.updates.stage, Stage::Ready(_)));
        assert_eq!(fake.checks.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn the_check_at_start_follows_the_preference_and_needs_an_updater() {
        let fake = Fake::new(Ok(None));
        let mut app = PdfCraftApp::for_unit_tests();
        app.update_check_at_start = false;
        app.set_updater(fake.clone());
        settle(&mut app);
        assert_eq!(fake.checks.load(Ordering::SeqCst), 0, "off in Preferences: nothing is asked at start");
        // Help ▸ Check for updates still asks.
        app.check_for_updates();
        settle(&mut app);
        assert_eq!(fake.checks.load(Ordering::SeqCst), 1);
        assert!(matches!(app.atlas.updates.stage, Stage::UpToDate));

        // A copy without an updater asks only when the user does.
        let calls = Arc::new(AtomicUsize::new(0));
        let mut app = PdfCraftApp::for_unit_tests();
        let counted = calls.clone();
        app.update_source = Some(Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(Release { version: "v99.0.0".into(), url: format!("{RELEASES_PAGE}/tag/v99.0.0") })
        }));
        settle(&mut app);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        app.check_for_updates();
        settle(&mut app);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(matches!(&app.atlas.updates.stage, Stage::Available(r) if r.version == "v99.0.0"));
    }

    #[test]
    fn a_download_finished_with_the_dialog_open_does_not_also_notify() {
        let fake = Fake::new(Ok(Some("v99.0.0".into())));
        let mut app = PdfCraftApp::for_unit_tests();
        app.set_updater(fake);
        app.check_for_updates();
        settle(&mut app);
        assert!(matches!(app.atlas.updates.stage, Stage::Ready(_)));
        assert!(app.posted_notices.is_empty());
        assert!(app.dialogs.is_open::<UpdatesDialog>(), "the dialog shows the outcome");
    }
}
