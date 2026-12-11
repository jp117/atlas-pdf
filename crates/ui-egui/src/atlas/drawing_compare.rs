//! Atlas fork: Atlas ▸ Compare drawing sets…: the active document is the new issue of a set, the
//! dialog picks the old one among the open documents, and the comparison runs off the GUI thread
//! with its progress on a card. The overlay it builds (`pdfcraft_atlas::drawing_compare`) opens as
//! a new tab with the Comments panel listing every change.
//!
//! The old set may be open in another window. The dialog, the progress card and the overlay
//! belong to the window the compare was chosen in, so each step runs with that window's state in
//! place (`PdfCraftApp::in_window`): the pass itself runs with the main window's.

use craft::ui::dialog::{DialogResult, dialog_id};
use craft::ui::patterns::form_dialogs::{DialogFields, HostedParamDialog, Param, ParamDialog, ParamKind};
use pdfcraft_atlas::drawing_compare::run::{Options, Outcome};
use pdfcraft_engine::DocId;

use crate::notices::{self, ProgressKey, ProgressNotice};
use crate::windows::WindowId;
use crate::{PdfCraftApp, RightPanel};

/// The key the dialog files its answer under.
const DIALOG_KEY: &str = "atlas.compare_drawings";

/// A comparison running in the background.
pub(crate) struct Job {
    /// The window the compare was chosen in, where its card and overlay show.
    window: WindowId,
    /// The new issue's name, for the overlay's.
    name: String,
    /// Sheets done and sheets in all, as the worker counts them.
    progress: std::sync::Arc<(std::sync::atomic::AtomicUsize, std::sync::atomic::AtomicUsize)>,
    shown: (usize, usize),
    result: std::sync::mpsc::Receiver<Result<Outcome, String>>,
}

/// Whether the active document has another open document, in any window, to be compared with,
/// and no comparison is running or being set up.
pub(crate) fn can_start(app: &PdfCraftApp) -> bool {
    app.atlas.compare.is_none() && app.atlas.compare_dialog.is_none() && app.active_ids().is_some() && open_documents(app).len() >= 2
}

/// Every open document, in every window, this window's first.
fn open_documents(app: &PdfCraftApp) -> Vec<DocId> {
    let mut ids: Vec<DocId> = Vec::new();
    for id in app.views.iter().chain(crate::windows::parked_views(app)).map(|v| v.id) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// Open the dialog: the old set among the other open documents, and whether the overlay keeps
/// only the sheets that changed.
pub(crate) fn open_dialog(app: &mut PdfCraftApp, ctx: &egui::Context) {
    let Some((_, new)) = app.active_ids() else { return };
    let others: Vec<(String, String)> = open_documents(app)
        .into_iter()
        .filter(|&id| id != new)
        .filter_map(|id| app.session.get(id).map(|d| (d.id.0.to_string(), d.name.clone())))
        .collect();
    if others.is_empty() {
        app.notify_error("Open the older issue of the drawing set first, then compare from the newer one.");
        return;
    }
    let new_name = app.session.get(new).map(|d| d.name.clone()).unwrap_or_default();
    let first = others.first().map(|(k, _)| k.clone()).unwrap_or_default();
    let fields = DialogFields::from_pairs([("old", first)]);
    let dialog = HostedParamDialog::new(ctx, DIALOG_KEY, fields, move |fields: &mut DialogFields| {
        let chosen = fields.text("old").filter(|o| !o.is_empty()).map(str::to_owned);
        let options = others.iter().map(|(key, name)| (key.clone(), name.clone().into())).collect();
        let params = vec![
            Param::new("old", "Old set:".to_owned(), ParamKind::choice(options, chosen.clone())),
            Param::read_only_text("new", "New set:".to_owned(), new_name.clone()),
            Param::new("changed_only", "Only sheets that changed".to_owned(), ParamKind::bool(true)),
        ];
        ParamDialog::new(DIALOG_KEY, "Compare drawing sets".to_owned(), params)
            .ok_label("Compare".into())
            .ok_enabled(chosen.is_some())
            .ok_reason("Choose the older set".into())
            .footer_note(
                "Sheets pair by sheet number. The overlay draws the old set red and the new set blue, so what both share is black; every change is a comment."
                    .to_owned(),
            )
    });
    crate::dialogs::host::open(app, dialog);
    app.atlas.compare_dialog = Some(app.current_window());
}

/// Once per frame: start the comparison the dialog asked for, and follow a running one.
pub(crate) fn pass(app: &mut PdfCraftApp, ctx: &egui::Context) {
    if let Some(window) = app.atlas.compare_asked.take() {
        app.in_window(window, |a| open_dialog(a, ctx));
    }
    if let Some(window) = app.atlas.compare_dialog {
        if app.has_window(window) {
            app.in_window(window, |a| answer(a, ctx));
        } else {
            // The window closed with the dialog in it.
            app.atlas.compare_dialog = None;
        }
    }
    if let Some(window) = app.atlas.compare.as_ref().map(|job| job.window) {
        app.in_window(window, |a| poll(a, ctx));
    }
}

/// Start the comparison the dialog asked for, once it closes with Compare.
fn answer(app: &mut PdfCraftApp, ctx: &egui::Context) {
    let Some(answer) = app.dialogs.take_by_id::<HostedParamDialog>(dialog_id(DIALOG_KEY)) else { return };
    app.atlas.compare_dialog = None;
    let DialogResult::Ok(result) = answer else { return };
    let chosen = result.fields.text("old").unwrap_or_default().to_owned();
    let changed_only = result.fields.bool("changed_only").unwrap_or(true);
    let old = open_documents(app).into_iter().find(|id| id.0.to_string() == chosen);
    if let (Some(old), Some((_, new))) = (old, app.active_ids()) {
        start(app, ctx, old, new, Options { changed_only });
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn source(app: &PdfCraftApp, id: DocId) -> Option<(pdfcraft_atlas::drawing_compare::run::Source, String)> {
    app.session
        .get(id)
        .map(|d| (pdfcraft_atlas::drawing_compare::run::Source { bytes: d.bytes.clone(), password: d.password.clone() }, d.name.clone()))
}

#[cfg(not(target_arch = "wasm32"))]
fn start(app: &mut PdfCraftApp, ctx: &egui::Context, old: DocId, new: DocId, options: Options) {
    use std::sync::atomic::Ordering;
    let (Some((old_src, _)), Some((new_src, name))) = (source(app, old), source(app, new)) else { return };
    let progress = std::sync::Arc::new((std::sync::atomic::AtomicUsize::new(0), std::sync::atomic::AtomicUsize::new(0)));
    let (tx, rx) = std::sync::mpsc::channel();
    let (counts, wake) = (progress.clone(), ctx.clone());
    let spawned = std::thread::Builder::new().name("drawing compare".into()).spawn(move || {
        let outcome = pdfcraft_atlas::drawing_compare::run::compare(&old_src, &new_src, options, &mut |done, total| {
            counts.0.store(done, Ordering::Relaxed);
            counts.1.store(total, Ordering::Relaxed);
            wake.request_repaint();
            true
        });
        // The receiver may be gone (the app quit): nothing to report to then.
        let _ = tx.send(outcome);
        wake.request_repaint();
    });
    match spawned {
        Ok(_) => {
            app.atlas.compare = Some(Job { window: app.current_window(), name, progress, shown: (usize::MAX, 0), result: rx });
            let label = "Reading the sheets…".to_owned();
            notices::set_progress(app, ProgressKey::Action, ProgressNotice { label, fraction: 0.0, cancellable: false });
        }
        Err(e) => app.notify_error(format!("The comparison could not start: {e}")),
    }
}

/// The web build has no threads to compare on.
#[cfg(target_arch = "wasm32")]
fn start(app: &mut PdfCraftApp, _ctx: &egui::Context, _old: DocId, _new: DocId, _options: Options) {
    app.notify_error("Comparing drawing sets needs the desktop app.");
}

fn poll(app: &mut PdfCraftApp, ctx: &egui::Context) {
    use std::sync::atomic::Ordering;
    let Some(job) = app.atlas.compare.as_mut() else { return };
    let finished = match job.result.try_recv() {
        Ok(outcome) => Some(outcome),
        Err(std::sync::mpsc::TryRecvError::Empty) => None,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err("the comparison stopped unexpectedly".to_owned())),
    };
    let Some(outcome) = finished else {
        let now = (job.progress.0.load(Ordering::Relaxed), job.progress.1.load(Ordering::Relaxed));
        if now != job.shown && now.1 > 0 {
            job.shown = now;
            let label = format!("Comparing sheet {} of {}", (now.0 + 1).min(now.1), now.1);
            let fraction = now.0 as f32 / now.1 as f32;
            notices::set_progress(app, ProgressKey::Action, ProgressNotice { label, fraction, cancellable: false });
        }
        return;
    };
    let name = job.name.clone();
    app.atlas.compare = None;
    notices::end_progress(app, ProgressKey::Action);
    match outcome {
        Err(e) => app.notify_error(format!("The drawing sets could not be compared: {e}")),
        Ok(outcome) => finish(app, ctx, &name, outcome),
    }
}

/// What the comparison found, in a line.
pub(crate) fn summary(outcome: &Outcome) -> String {
    let sheets = outcome.sheets.len();
    match (outcome.changed_sheets(), outcome.changes()) {
        (0, _) => format!("No changes found on {sheets} sheets"),
        (1, 1) => format!("1 change on 1 of {sheets} sheets"),
        (changed, n) => format!("{n} changes on {changed} of {sheets} sheets"),
    }
}

fn finish(app: &mut PdfCraftApp, ctx: &egui::Context, name: &str, outcome: Outcome) {
    let message = summary(&outcome);
    let Some(bytes) = outcome.overlay else {
        app.notify(message);
        return;
    };
    let stem = name.strip_suffix(".pdf").or_else(|| name.strip_suffix(".PDF")).unwrap_or(name);
    match app.open_bytes(ctx, &format!("Compare - {stem}.pdf"), None, bytes) {
        Ok(()) => {
            if app.right() != Some(RightPanel::Comments) {
                app.choose_right_panel(Some(RightPanel::Comments));
            }
            app.notify(format!("{message}. Red is only in the old set, blue only in the new."));
        }
        Err(e) => app.notify_error(e),
    }
}
