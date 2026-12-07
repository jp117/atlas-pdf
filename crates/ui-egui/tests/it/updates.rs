//! Help ▸ Check for updates (issue #28), with stand-in release sources and updaters (no network).
//!
//! Atlas fork: Atlas PDF's own update flow (`atlas::updates`), not craft-update's. A copy without
//! an updater asks the `UpdateSource` it was built with and offers the release page; a copy with
//! one (Setup's install, the AppImage) checks at start, downloads in the background and offers
//! Restart now.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

use craft::host::Host;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pdfcraft_engine::{Edit, FieldValue};
use pdfcraft_ui_egui::PdfCraftApp;
use pdfcraft_ui_egui::settings::import_json;
use pdfcraft_ui_egui::updates::{Release, UpdateSource, Updater, is_newer};

use crate::control::{info, services_asking};
use crate::support::AppHarness as _;

fn release(tag: &str) -> Release {
    Release { version: tag.to_string(), url: format!("https://github.com/jp117/atlas-pdf/releases/tag/{tag}") }
}

/// A source that always answers `answer`: the latest release's tag, or an error.
fn source(answer: Result<&str, &str>) -> UpdateSource {
    let answer = answer.map(release).map_err(str::to_string);
    Arc::new(move || answer.clone())
}

/// A source that counts the times it is asked and always offers `v99.0.0`.
fn counting_source(calls: &Arc<AtomicUsize>) -> UpdateSource {
    let calls = calls.clone();
    Arc::new(move || {
        calls.fetch_add(1, SeqCst);
        Ok(release("v99.0.0"))
    })
}

/// An installed copy's updater: always finds `v99.0.0`, downloads it at once, and counts.
#[derive(Default)]
struct FakeUpdater {
    checks: AtomicUsize,
    reopen: AtomicBool,
}

impl Updater for FakeUpdater {
    fn check(&self) -> Result<Option<String>, String> {
        self.checks.fetch_add(1, SeqCst);
        Ok(Some("v99.0.0".into()))
    }
    fn download(&self) -> Result<(), String> {
        Ok(())
    }
    fn reopen_after_install(&self, reopen: bool) {
        self.reopen.store(reopen, SeqCst);
    }
}

/// An app on the default host whose update check asks `source`.
fn app_asking(source: UpdateSource) -> PdfCraftApp {
    let host = Arc::new(Host::builder(info()).build());
    let mut app = PdfCraftApp::with_host(host, services_asking(Some(source)));
    app.set_option(&egui::Context::default(), "language", "en").unwrap();
    app
}

fn harness(answer: Result<&str, &str>) -> Harness<'static, PdfCraftApp> {
    let source = source(answer);
    Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        app_asking(source)
    })
}

/// Run frames until the background check or download has reported. By what the dialog shows, with
/// the same 30-second deadline as `support::wait_until`, not for a fixed time: under load the
/// check's thread can take longer (#1277).
fn settle(h: &mut Harness<'static, PdfCraftApp>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        h.run_steps(2);
        if h.query_by_label_contains("Checking for a newer version").is_none() && h.query_by_label_contains("Downloading").is_none() {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "timed out waiting for the update check");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.run_steps(2);
}

/// The address the next frames ask the system to open, if any.
fn opened_url(h: &mut Harness<'static, PdfCraftApp>) -> Option<String> {
    for _ in 0..8 {
        h.run_steps(1);
        let url = h.output().platform_output.commands.iter().find_map(|c| match c {
            egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        });
        if url.is_some() {
            return url;
        }
    }
    None
}

#[test]
fn versions_compare_by_number() {
    assert!(is_newer("v0.2.0", "0.1.1"));
    assert!(is_newer("v0.1.10", "0.1.9"));
    assert!(is_newer("1", "0.9.9"));
    assert!(!is_newer("v0.1.1", "0.1.1"));
    assert!(!is_newer("v0.1.0", "0.1.1"));
    assert!(!is_newer("v0.1.1-beta.2", "0.1.1"), "suffixes are ignored");
    assert!(!is_newer("nightly", "0.1.1"), "a tag that isn't a version is never newer");
    assert!(!is_newer("v1.2.3.4", "0.1.1"));
    assert!(!is_newer("v99999999999999999999.0.0", "0.1.1"), "out of range");
}

#[test]
fn a_newer_release_is_offered_for_download() {
    let mut h = harness(Ok("v99.0.0"));
    assert!(h.execute("help.check_updates"));
    settle(&mut h);
    h.get_by_label_contains("Atlas PDF 99.0.0 is available");
    h.get_by_label("Download");
    h.get_by_label("Later").click();
    h.run_steps(3);
    assert!(h.query_by_label_contains("is available").is_none(), "Later closes the dialog");

    assert!(h.execute("help.check_updates"));
    settle(&mut h);
    h.get_by_label("Download").click();
    assert_eq!(opened_url(&mut h), Some(release("v99.0.0").url), "Download opens the release's page");
    h.run_steps(3);
    assert!(h.query_by_label_contains("is available").is_none(), "Download closes the dialog");
}

#[test]
fn an_up_to_date_or_failed_check_says_so() {
    let mut h = harness(Ok(concat!("v", env!("CARGO_PKG_VERSION"))));
    assert!(h.execute("help.check_updates"));
    settle(&mut h);
    h.get_by_label_contains("is up to date");
    assert!(h.query_by_label("Download").is_none());

    let mut h = harness(Err("couldn't reach GitHub"));
    assert!(h.execute("help.check_updates"));
    settle(&mut h);
    h.get_by_label_contains("Couldn't check for updates: couldn't reach GitHub");
}

#[test]
fn without_a_source_the_releases_page_opens() {
    let mut h = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_eframe(|cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::control::new_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app
    });
    h.run_steps(2);
    assert!(h.execute("help.check_updates"));
    assert_eq!(opened_url(&mut h).as_deref(), Some(pdfcraft_ui_egui::updates::RELEASES_PAGE));
}

#[test]
fn a_copy_without_an_updater_asks_only_when_the_user_checks() {
    // The check at start is on by default, but only installed copies run it.
    let calls = Arc::new(AtomicUsize::new(0));
    let source = counting_source(&calls);
    let mut h = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        app_asking(source)
    });
    assert!(h.state().update_check_at_start);
    settle(&mut h);
    assert_eq!(calls.load(SeqCst), 0);
    assert!(h.query_by_label_contains("is available").is_none());
    assert!(h.execute("help.check_updates"));
    settle(&mut h);
    assert_eq!(calls.load(SeqCst), 1);
    h.get_by_label_contains("Atlas PDF 99.0.0 is available");
}

/// An installed copy's start, with `settings` applied, and its updater.
fn installed_with(settings: &'static str) -> (Harness<'static, PdfCraftApp>, Arc<FakeUpdater>) {
    let updater = Arc::new(FakeUpdater::default());
    let given = updater.clone();
    let h = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = app_asking(source(Ok("v0.0.1")));
        app.apply_settings(&import_json(settings).0);
        app.set_updater(given);
        app
    });
    (h, updater)
}

/// Run frames for `time`, or until the updater has been asked. The check at start shows nothing
/// while it runs, so `settle` can't wait for it.
fn run_until_asked(h: &mut Harness<'static, PdfCraftApp>, updater: &FakeUpdater, time: std::time::Duration) {
    let deadline = std::time::Instant::now() + time;
    while updater.checks.load(SeqCst) == 0 && std::time::Instant::now() < deadline {
        h.run_steps(2);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Whether the settings the app would save have the check at start on; an app that saved no value
/// has the default, which is on.
fn check_at_start_saved(app: &PdfCraftApp) -> bool {
    app.settings_snapshot().layout.update_check_at_start.unwrap_or(true)
}

#[test]
fn the_preference_keeps_an_installed_copys_check_at_start_from_reaching_the_network() {
    assert!(check_at_start_saved(&app_asking(source(Ok("v0.0.1")))), "on by default");

    // The same start with the preference left on does ask, so a count of none below means the
    // preference held the check back and not that it hadn't run yet.
    let (mut h, updater) = installed_with("{}");
    run_until_asked(&mut h, &updater, std::time::Duration::from_secs(30));
    assert_eq!(updater.checks.load(SeqCst), 1, "on, an installed copy asks at start");

    let (mut h, updater) = installed_with(r#"{"update_check_at_start": false}"#);
    run_until_asked(&mut h, &updater, std::time::Duration::from_millis(500));
    assert_eq!(updater.checks.load(SeqCst), 0, "nothing is asked at start");

    let mut restarted = app_asking(source(Ok("v0.0.1")));
    restarted.apply_settings(&h.state().settings_snapshot());
    assert!(!check_at_start_saved(&restarted), "the choice is kept");

    // Help ▸ Check for updates still asks.
    assert!(h.execute("help.check_updates"));
    settle(&mut h);
    assert_eq!(updater.checks.load(SeqCst), 1);
    h.get_by_label_contains("Atlas PDF 99.0.0 is ready");
}

#[test]
fn settings_from_the_old_opt_in_leave_the_check_at_start_on() {
    let mut app = app_asking(source(Ok("v0.0.1")));
    app.apply_settings(&import_json(r#"{"check_updates_at_start": false}"#).0);
    assert!(check_at_start_saved(&app), "a key of the removed option decides nothing");
    assert_ne!(app.settings_snapshot().layout.update_check_at_start, Some(false));
}

/// An installed copy with an unsaved change to a form in a new temporary folder, which Save writes
/// without asking where; its update has downloaded and the dialog says so. Returns the updater and
/// the document's path too.
fn app_with_unsaved_file(test: &str) -> (Harness<'static, PdfCraftApp>, Arc<FakeUpdater>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("pdfcraft-ui-updates-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("source.pdf");
    let bytes = include_bytes!("../data/form.pdf").to_vec();
    std::fs::write(&path, &bytes).unwrap();
    let (mut h, updater) = installed_with("{}");
    settle(&mut h);
    let app = h.state_mut();
    app.open_bytes(&egui::Context::default(), "source.pdf", Some(path.to_string_lossy().into_owned()), bytes).unwrap();
    assert!(app.apply_edit(&egui::Context::default(), Edit::SetFieldValue { name: "name".into(), value: FieldValue::Text("Changed".into()) }));
    assert!(h.execute("help.check_updates"));
    settle(&mut h);
    // The check at start has already said "is ready" in a notice; the dialog offers to restart.
    h.get_by_label("Restart now");
    (h, updater, path)
}

/// Presses the button `label` of the question on screen: the last match, since the question draws
/// over the toolbar's own buttons.
fn press_in_the_question(h: &mut Harness<'static, PdfCraftApp>, label: &str) {
    h.query_all_by_label(label).last().unwrap_or_else(|| panic!("the question has a {label} button")).click();
    h.run_steps(3);
}

fn close_requested(h: &Harness<'static, PdfCraftApp>) -> bool {
    h.output().viewport_output.values().any(|v| v.commands.iter().any(|c| matches!(c, egui::ViewportCommand::Close)))
}

/// A downloaded update whose Restart now meets unsaved work asks about it first, and Cancel keeps
/// the app open with its document still unsaved.
#[test]
fn restart_now_with_unsaved_changes_asks_first_and_cancel_keeps_the_app() {
    let (mut h, updater, path) = app_with_unsaved_file("cancel");
    h.get_by_label("Restart now").click();
    h.run_steps(3);
    assert!(updater.reopen.load(SeqCst), "the update is asked to reopen the app");
    assert!(h.query_by_label("Restart now").is_none(), "the update dialog closes");
    assert!(!h.state().dialogs.open_dialogs().is_empty(), "the unsaved-changes question is on the host");
    press_in_the_question(&mut h, "Cancel");
    assert!(h.state().dialogs.open_dialogs().is_empty(), "Cancel closes the question");
    assert!(!close_requested(&h), "Cancel keeps the app open");
    assert!(h.state().first_dirty().is_some(), "the change is still unsaved");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// Saving at the question writes the edited file, and the app then quits.
#[test]
fn saving_at_the_restart_question_writes_the_file_and_quits() {
    let (mut h, _updater, path) = app_with_unsaved_file("save");
    h.get_by_label("Restart now").click();
    h.run_steps(3);
    assert!(!h.state().dialogs.open_dialogs().is_empty(), "the unsaved-changes question is on the host");
    h.query_all_by_label("Save").last().expect("the question has a Save button").click();
    let quit = crate::support::step_until(&mut h, |h| close_requested(h));
    assert!(quit, "the app quits once the document is saved");

    let mut reopened = crate::control::new_app();
    reopened.open_bytes(&egui::Context::default(), "source.pdf", Some(path.to_string_lossy().into_owned()), std::fs::read(&path).unwrap()).unwrap();
    let doc = reopened.session.get(reopened.views[0].id).unwrap();
    let name = doc.form.iter().find(|f| f.name == "name").and_then(|f| f.value.first().cloned());
    assert_eq!(name.as_deref(), Some("Changed"), "the change is in the file");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}
