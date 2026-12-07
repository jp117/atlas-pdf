use craft::quit::{CloseAnswer, CloseGuard, CloseScope, GuardStep};
use craft::ui::dialog::UnsavedChangesDialog;
use craft::ui::runtime::windows::{WindowAction, WindowHost};
use craft::ui::shell::embed::CloseDecision;
use pdfcraft_engine::DocId;

<<<<<<< HEAD
/// What the user was doing when we asked whether to save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseRequest {
    /// Close this document's tab. By id, not tab index: tabs can close and shift while a save
    /// panel is open.
    Tab(pdfcraft_engine::DocId),
    /// Quit the application once every dirty document is resolved.
    Quit,
    /// File ▸ Close all: like Quit, but the application stays open.
    All,
    /// Close this window (not the main one) once every dirty document in it is resolved.
    Window,
=======
use super::PdfCraftApp;
use super::SaveTarget;

/// Closes the root window once the app allows it; the close reaches [`PdfCraftApp::close_requested`].
fn close_root_window(ctx: &egui::Context) {
    let _ = WindowHost::of(ctx).act(egui::ViewportId::ROOT, WindowAction::Close);
    ctx.request_repaint();
>>>>>>> v0.23.2
}

impl PdfCraftApp {
    /// Close a tab, asking first if it has unsaved changes. A document under OCR review stays
    /// open until the review is accepted or rejected.
    pub fn request_close_tab(&mut self, ctx: &egui::Context, index: usize) {
        if self.hold_close_for_ocr_review(index) {
            return;
        }
        // Text typed into a field counts as an unsaved change. Another tab of the document (split
        // view) keeps the document's changes open, so closing this one asks only about its own.
        if self.asks_before_closing(index)
            && let Some(id) = self.views.get(index).map(|v| v.id)
        {
            if self.has_twin(index) {
                // The question is about this tab of the document (`asking_tab`).
                self.active = Some(index);
            }
            self.begin_close(ctx, CloseScope::Close, vec![id]);
        } else {
            self.close_tab(index);
        }
    }

    /// File ▸ Close all: clean documents close at once; each one with unsaved changes asks.
    /// While a document is under OCR review, nothing closes: the review comes forward first.
    pub fn close_all(&mut self, ctx: &egui::Context) {
        if self.hold_for_any_ocr_review() {
            return;
        }
        for i in (0..self.views.len()).rev() {
            if !self.has_unsaved_work(i) {
                self.close_tab(i);
            }
        }
        let dirty = self.dirty_documents();
        self.begin_close(ctx, CloseScope::Close, dirty);
    }

    /// File ▸ Revert on the active document: asks, and reverts it unless the user cancels.
    // PLAN: the `file.revert` command (commands.rs, owner pdf-hub) calls this in place of the `Dialog::Revert` confirmation.
    pub fn request_revert(&mut self, ctx: &egui::Context) {
        let Some((_, id)) = self.active_ids() else { return };
        self.begin_close(ctx, CloseScope::Revert, vec![id]);
    }

    /// A document whose OCR review is still open (a run, or a reading not yet accepted or
    /// rejected) does not close under it: closing would leave the review with nothing to apply
    /// to (#6485). The document comes to the front with its review, and a notice says what to
    /// do. Whether the close was held.
    pub(crate) fn hold_close_for_ocr_review(&mut self, index: usize) -> bool {
        let Some(id) = self.views.get(index).map(|v| v.id) else { return false };
        if !self.ocr_verify.holds_reading_of(id) {
            return false;
        }
        self.active = Some(index);
        self.ocr_verify.open = true;
        self.notify_tr("Accept or reject the OCR review before closing this document");
        true
    }

    /// Close all and Quit close every document, so a document under OCR review holds them too
    /// ([`Self::hold_close_for_ocr_review`]), even when it has no unsaved changes. Whether they
    /// were held.
    fn hold_for_any_ocr_review(&mut self) -> bool {
        self.ocr_review_index().is_some_and(|i| self.hold_close_for_ocr_review(i))
    }

    /// The tab of the document whose OCR review is still open, if any.
    fn ocr_review_index(&self) -> Option<usize> {
        self.views.iter().position(|v| self.ocr_verify.holds_reading_of(v.id))
    }

    /// The reversion itself, once the user confirmed it through the close guard's Revert question.
    pub fn revert_active(&mut self, ctx: &egui::Context) {
        let Some((_, id)) = self.active_ids() else { return };
        match self.session.revert(id) {
            Ok(()) => {
                if let Some(i) = self.active
                    && let Some(d) = self.session.get(id)
                {
                    let view = &mut self.views[i];
                    view.document_changed(ctx, &d.info);
                    // Revert discards this source's uncommitted typing as well as model edits.
                    // Otherwise a later Save could write a rejected draft back into the file.
                    view.session.forms.focus = None;
                    // The focus goes with them, running no exit: a script changing the document
                    // just reverted would only make it unsaved again.
                    view.session.forms.focused = None;
                    view.session.forms.committed = None;
                    view.session.forms.unbaked.clear();
                    view.session.pending_edit = None;
                    // The redactions applied since the last save are discarded too. Those in the
                    // last web download stay, so later downloads keep the `_Redacted` name.
                    view.redactions_applied = view.redactions_downloaded;
                    view.redactions_undone_after_save = 0;
                    view.saved_redactions_cut_off = false;
                }
                // A signature placed since the last save is gone with the rest: the next save
                // doesn't ask to lock it (#2149).
                self.placed_signatures.remove(&id);
                self.notify_tr("Reverted to the last saved version");
            }
            Err(e) => self.notify_error(e),
        }
    }

    /// The first tab with unsaved changes.
    pub fn first_dirty(&self) -> Option<usize> {
        (0..self.views.len()).find(|&i| self.has_unsaved_work(i))
    }

<<<<<<< HEAD
    /// Answer the save prompt: `Some(true)` save, `Some(false)` discard, `None` cancel.
    pub fn resolve_close(&mut self, ctx: &egui::Context, choice: Option<bool>) {
        let Some(req) = self.close_request.take() else { return };
        // The next question (another dirty document) starts on Save again.
        self.save_prompt_button = Default::default();
        let index = match req {
            CloseRequest::Tab(id) => match self.asking_tab(id) {
                Some(i) => i,
                None => return, // already closed
            },
            CloseRequest::Quit | CloseRequest::All | CloseRequest::Window => match self.first_dirty() {
                Some(i) => i,
                None => {
                    match req {
                        CloseRequest::Quit => self.quit(ctx),
                        CloseRequest::Window => self.queue_window_op(crate::WindowOp::Close(self.current_window())),
                        _ => {}
                    }
                    return;
                }
            },
        };
        // Quitting closes the unsaved tabs one by one (and brings each forward to save it):
        // remember what was open, and which tab was active, before the first one goes (#442).
        if req == CloseRequest::Quit {
            match choice {
                Some(_) => self.note_quit_session(),
                None => self.forget_quit_session(),
            }
        }
        match choice {
            None => {} // cancelled: nothing closes
            Some(false) => self.close_and_continue(ctx, index, req),
            Some(true) => {
                let Some(id) = self.views.get(index).map(|v| v.id) else { return };
                // Bring the document forward: what's typed in its form is committed and saved
                // with it, and a field that rejects the value is shown where the user can fix it.
                self.active = Some(index);
                // Close only once the save has actually been written, which may be on a later
                // frame when the user has to choose where. A failed or cancelled save keeps the
                // document open.
                let ctx = ctx.clone();
                self.save_then(index, SaveTarget::InPlace, move |app| {
                    if let Some(i) = app.asking_tab(id) {
                        app.close_and_continue(&ctx, i, req);
                    }
                });
=======
    /// The documents with unsaved changes, in tab order, each once (split view shows one twice).
    fn dirty_documents(&self) -> Vec<DocId> {
        let mut out = Vec::new();
        for (i, view) in self.views.iter().enumerate() {
            if self.has_unsaved_work(i) && !out.contains(&view.id) {
                out.push(view.id);
>>>>>>> v0.23.2
            }
        }
        out
    }

    /// The tab a close question about document `id` is about: the active one when it shows `id`
    /// (in split view two tabs can), else the document's first.
    pub(crate) fn asking_tab(&self, id: DocId) -> Option<usize> {
        self.active.filter(|&a| self.views.get(a).is_some_and(|v| v.id == id)).or_else(|| self.views.iter().position(|v| v.id == id))
    }

<<<<<<< HEAD
    /// Close tab `index` for a close request, then ask about the next dirty document, or quit.
    /// The save it waited for may have taken a later frame (the user choosing where), and an OCR
    /// review started meanwhile holds the close as it holds a new one: the document stays open,
    /// and Quit or Close all stops there.
    pub(crate) fn close_and_continue(&mut self, ctx: &egui::Context, index: usize, req: CloseRequest) {
        // Quit, Close all and closing a window (Atlas's tabs across windows) close every tab.
        let whole = !matches!(req, CloseRequest::Tab(_));
        if self.hold_close_for_ocr_review(index) || (whole && self.hold_for_any_ocr_review()) {
            if req == CloseRequest::Quit {
                self.forget_quit_session();
            }
            return;
        }
        self.close_tab(index);
        // A newer prompt wins: the user may have started another close while a save was pending,
        // and seen its question, which keeps counting as seen.
        if whole && self.close_request.is_none() {
            match self.first_dirty() {
                Some(_) => {
                    // A question about the next document is a new one.
                    self.save_prompt_seen = false;
                    self.close_request = Some(req);
                }
                None if req == CloseRequest::Quit => self.quit(ctx),
                None if req == CloseRequest::Window => self.queue_window_op(crate::WindowOp::Close(self.current_window())),
                None => {}
            }
=======
    /// Starts the unsaved-changes question for `docs` under `scope`. A newer operation replaces
    /// one still asking; a quit it replaces is called off.
    pub(crate) fn begin_close(&mut self, ctx: &egui::Context, scope: CloseScope, docs: Vec<DocId>) {
        let Some(first) = docs.first().copied() else { return };
        if self.close_guard.as_ref().is_some_and(|g| g.scope() == CloseScope::Quit) {
            self.session_keeper.quit_cancelled();
>>>>>>> v0.23.2
        }
        self.close_guard = Some(CloseGuard::new(scope, docs));
        self.run_guard_step(ctx, GuardStep::Ask(first));
    }

    /// Request a normal application exit, preserving every unsaved document until answered.
<<<<<<< HEAD
    /// Returns false while the existing save/discard/cancel prompt needs a decision, or while an
    /// OCR review is still to be accepted or rejected.
    pub fn request_quit(&mut self, ctx: &egui::Context) -> bool {
        // Asked from another window: the main window asks, with every window's tabs in it.
        if self.current_window() != crate::WindowId::ROOT {
            self.queue_window_op(crate::WindowOp::MergeAll);
            self.queue_window_op(crate::WindowOp::Quit);
            return false;
        }
        if self.work_at_risk() {
            // Every document holding up the quit is brought forward, so they all come here first.
            self.merge_all_windows();
        }
=======
    /// Returns false while the save/discard/cancel questions need a decision, or while an OCR
    /// review is still to be accepted or rejected.
    pub(crate) fn request_quit(&mut self, ctx: &egui::Context) -> bool {
>>>>>>> v0.23.2
        if self.hold_for_any_ocr_review() {
            ctx.request_repaint();
            return false;
        }
        let dirty = self.dirty_documents();
        if dirty.is_empty() {
            close_root_window(ctx);
            return true;
        }
        // A second quit while the quit is asking leaves the question as it is, as a second close of the window does.
        if !self.close_guard.as_ref().is_some_and(|g| g.scope() == CloseScope::Quit) {
            self.begin_close(ctx, CloseScope::Quit, dirty);
        }
        ctx.request_repaint();
        false
    }

    /// The window's close, the one exit decision: held while an OCR review is open or a document
    /// has unsaved changes (text typed into a field counts), with the question asked; otherwise
    /// the window closes and nothing is left to recover.
    pub(crate) fn close_requested(&mut self, ctx: &egui::Context) -> CloseDecision {
        if self.hold_for_any_ocr_review() {
            if self.close_guard.as_ref().is_some_and(|g| g.scope() == CloseScope::Quit) {
                self.close_guard = None;
                self.session_keeper.quit_cancelled();
            }
            return CloseDecision::Hold;
        }
        let dirty = self.dirty_documents();
        if !dirty.is_empty() {
            // A second close of the window while the quit is asking leaves the question as it is.
            if !self.close_guard.as_ref().is_some_and(|g| g.scope() == CloseScope::Quit) {
                self.begin_close(ctx, CloseScope::Quit, dirty);
            }
            return CloseDecision::Hold;
        }
        self.shutdown_recovery();
        CloseDecision::Close
    }

    /// Takes the answer of the unsaved-changes dialog and runs what follows. Called once per
    /// frame with the dialogs' other results.
    pub(crate) fn close_guard_pass(&mut self, ctx: &egui::Context) {
        let Some(result) = self.dialogs.take::<UnsavedChangesDialog>() else { return };
        let (answer, all) = result.ok().map_or((CloseAnswer::Cancel, false), |a| (a.answer, a.apply_to_all));
        self.answer_close(ctx, answer, all);
        ctx.request_repaint();
    }

    /// Gives the guard the user's answer for the document it asks about.
    fn answer_close(&mut self, ctx: &egui::Context, answer: CloseAnswer, all: bool) {
        let Some(scope) = self.close_guard.as_ref().map(|g| g.scope()) else { return };
        // Quitting closes the unsaved tabs one by one (and brings each forward to save it):
        // remember what was open, and which tab was active, before the first one goes (#442).
        if scope == CloseScope::Quit && answer != CloseAnswer::Cancel {
            let open = self.open_session();
            self.session_keeper.quit_started(|| open);
        }
        let Some(guard) = self.close_guard.as_mut() else { return };
        let step = if all { guard.answer_all(answer) } else { guard.answer(answer) };
        self.run_guard_step(ctx, step);
    }

    /// Runs the guard's steps until one waits for the user or a save.
    fn run_guard_step(&mut self, ctx: &egui::Context, first: GuardStep<DocId>) {
        let mut step = first;
        loop {
            match step {
                GuardStep::Ask(doc) => {
                    self.ask_close(ctx, doc);
                    return;
                }
                GuardStep::Save(doc) => {
                    self.save_for_guard(ctx, doc);
                    return;
                }
                GuardStep::Discard(doc) => {
                    if self.discard_for_guard(ctx, doc) {
                        self.end_close_guard(ctx, false);
                        return;
                    }
                    let Some(guard) = self.close_guard.as_mut() else { return };
                    step = guard.discarded();
                }
                GuardStep::Cancelled => {
                    self.end_close_guard(ctx, false);
                    return;
                }
                GuardStep::Finished => {
                    self.end_close_guard(ctx, true);
                    return;
                }
            }
        }
    }

<<<<<<< HEAD
    fn quit(&mut self, ctx: &egui::Context) {
        self.allow_quit = true;
        // The main window's close is the application's, whichever window asked.
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
=======
    /// Opens the question about `doc`. A document that has no tab left, or was saved by other
    /// means meanwhile, is answered as discarded: there is nothing to ask.
    fn ask_close(&mut self, ctx: &egui::Context, doc: DocId) {
        let Some(scope) = self.close_guard.as_ref().map(|g| g.scope()) else { return };
        let asks = self.asking_tab(doc).is_some_and(|i| scope == CloseScope::Revert || self.has_unsaved_work(i));
        if !asks {
            self.answer_close(ctx, CloseAnswer::DontSave, false);
            return;
        }
        let name = self.session.get(doc).map(|d| d.name.clone()).unwrap_or_default();
        let shown = crate::dialogs::shorten_middle(&name, 80);
        // Production asks about each document in turn, with no Apply to All box (`remaining(1)` leaves it out).
        // The question as production words it, on every platform: the name in the title, the consequence as a note.
        let dialog = UnsavedChangesDialog::new(scope, shown.clone()).remaining(1);
        let dialog = if scope == CloseScope::Revert {
            dialog
        } else {
            let template = match scope {
                CloseScope::Quit => tl!("Save changes to “{name}” before quitting?"),
                _ => tl!("Save changes to “{name}” before closing?"),
            };
            dialog
                .document_wording(true)
                .title(crate::i18n::fmt(template, &[("name", &shown)]))
                .message(tl!("Your changes will be lost if you don't save them."))
                .icon(craft::behavior::IconId::new("save"))
                .dont_save_label(tl!("Don't save"))
        };
        self.close_guard_dialog = Some(self.dialogs.open(dialog));
>>>>>>> v0.23.2
    }

    /// Saves `doc`, then lets the guard go on. The save may finish on a later frame (the user
    /// choosing where); a failed or cancelled one ends the whole operation.
    fn save_for_guard(&mut self, ctx: &egui::Context, doc: DocId) {
        let Some(index) = self.asking_tab(doc) else {
            if let Some(step) = self.close_guard.as_mut().map(|g| g.saved()) {
                self.run_guard_step(ctx, step);
            }
            return;
        };
        // Bring the document forward: what's typed in its form is committed and saved with it,
        // and a field that rejects the value is shown where the user can fix it.
        self.active = Some(index);
        // `save_then` returns false both for a save that waits for the user and for one that did
        // not start, so the failure end is its `failed` continuation, never the return value.
        self.save_then(ctx, index, SaveTarget::InPlace, move |app, ctx| app.guard_saved(ctx, doc), move |app, ctx| app.guard_save_failed(ctx, doc));
    }

    /// The save `doc`'s question waited for failed or was cancelled: the guard ends the whole
    /// operation and the document stays open.
    fn guard_save_failed(&mut self, ctx: &egui::Context, doc: DocId) {
        if self.close_guard.as_ref().and_then(|g| g.current()) != Some(&doc) {
            return;
        }
        let Some(step) = self.close_guard.as_mut().map(|g| g.save_failed()) else { return };
        self.run_guard_step(ctx, step);
    }

    /// Whether a quit is waiting on the user's answers.
    pub(crate) fn quitting(&self) -> bool {
        self.close_guard.as_ref().is_some_and(|g| g.scope() == CloseScope::Quit)
    }

    /// The save `doc`'s question waited for was written: its tab closes and the guard goes on.
    /// An OCR review started meanwhile holds the close as it holds a new one.
    fn guard_saved(&mut self, ctx: &egui::Context, doc: DocId) {
        let current = self.close_guard.as_ref().and_then(|g| g.current()) == Some(&doc);
        if let Some(i) = self.asking_tab(doc) {
            if self.hold_close_for_ocr_review(i) {
                if current {
                    self.end_close_guard(ctx, false);
                }
                return;
            }
            self.close_tab(i);
        }
        if !current {
            return;
        }
        let Some(step) = self.close_guard.as_mut().map(|g| g.saved()) else { return };
        self.run_guard_step(ctx, step);
    }

    /// Closes `doc`'s tab without saving (a revert keeps the tab and goes back to the saved file).
    /// Whether an OCR review held it.
    fn discard_for_guard(&mut self, ctx: &egui::Context, doc: DocId) -> bool {
        let Some(index) = self.asking_tab(doc) else { return false };
        if self.close_guard.as_ref().is_some_and(|g| g.scope() == CloseScope::Revert) {
            self.active = Some(index);
            self.revert_active(ctx);
            return false;
        }
        if self.hold_close_for_ocr_review(index) {
            return true;
        }
        self.close_tab(index);
        false
    }

    /// The guard is done. A finished quit closes the window, which asks `close_requested` again
    /// and finds nothing left at risk; a quit that ended cancelled or held is called off.
    fn end_close_guard(&mut self, ctx: &egui::Context, finished: bool) {
        self.close_guard_dialog = None;
        // Keep the completed quit until the window closes: settings still need the session saved
        // before the guard closed its documents.
        if finished && self.close_guard.as_ref().is_some_and(|guard| guard.scope() == CloseScope::Quit) {
            close_root_window(ctx);
            return;
        }
        let Some(guard) = self.close_guard.take() else { return };
        if guard.scope() != CloseScope::Quit {
            return;
        }
        self.session_keeper.quit_cancelled();
    }

    /// Whether leaving would lose work, in any window: a document with unsaved changes, or an OCR
    /// review not yet accepted or rejected. The browser's reload warning and the embedding page
    /// (`host_dirty`) both hear this.
    pub(crate) fn work_at_risk(&self) -> bool {
        self.any_unsaved_work() || self.all_views().any(|(_, v)| self.ocr_verify.holds_reading_of(v.id))
    }
}

<<<<<<< HEAD
    /// Intercept the main window's close while documents, in any window, have unsaved changes or
    /// an OCR review is open (⌘Q is read per window, in `window_logic`).
    pub(crate) fn guard_quit(&mut self, ctx: &egui::Context) {
        // egui's default quit shortcut ignores extra Alt/Shift, including Ctrl+Alt+Q for '@'.
        ctx.options_mut(|o| o.quit_shortcuts.clear());
        self.hold_close_for_unsaved(ctx);
    }

    /// The main window's close: held back with the "save changes?" question while something is
    /// unsaved. Also run after a frame whose logic panicked before `guard_quit` (#3914).
    pub(crate) fn hold_close_for_unsaved(&mut self, ctx: &egui::Context) {
        self.sync_unsaved_flag();
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        // Work at risk in any window holds the close: `first_dirty` counts text typed into a
        // field as an unsaved change.
        if !self.allow_quit && self.work_at_risk() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            // Every document holding up the quit is brought forward, so they all come here first.
            self.merge_all_windows();
            if !self.hold_for_any_ocr_review() {
                self.close_request = Some(CloseRequest::Quit);
            }
        } else {
            // A clean quit: nothing is left to recover, and the last session remembers every
            // window's files (the other windows go with the app).
            self.merge_all_windows();
            self.shutdown_recovery();
        }
    }

    /// Ask for the user's attention when the "save changes?" question opens while PdfCraft is in
    /// the background (Quit in the Dock menu, logging out, or an agent quitting), and withdraw the
    /// request once the user comes back or the question is answered.
    ///
    /// The question holds up the quit the user asked for, so the request is critical, as AppKit
    /// makes it for a modal panel that an inactive app presents: the Dock icon bounces until
    /// PdfCraft is active, Windows flashes the taskbar button until the window is in front, and
    /// X11 sets the urgency hint, which stays until it is reset. A question that opens in front
    /// asks nothing, and neither does leaving it open: the user has seen it. Each document asked
    /// about when quitting is a new question, so one that opens in the background asks even after
    /// a question the user saw; a request that still stands carries over to it.
    pub(crate) fn attend_save_prompt(&mut self, ctx: &egui::Context) {
        let open = self.close_request.is_some();
        let focused = ctx.input(|i| i.focused);
        if self.save_prompt_attention {
            if focused || !open {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Reset));
                self.save_prompt_attention = false;
            }
        } else if open && !self.save_prompt_seen && !focused {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Critical));
            self.save_prompt_attention = true;
        }
        self.save_prompt_seen = open;
=======
#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use craft::host::{AppInfo, Host, ManualJobs, ScriptedFiles};
    use craft::ui::dialog::UnsavedChangesDialog;
    use craft::ui::shell::embed::CloseDecision;

    use crate::PdfCraftApp;

    fn app() -> PdfCraftApp {
        let info = AppInfo { id: "pdfcraft", name: "PdfCraft", version: env!("CARGO_PKG_VERSION") };
        let host = Host::builder(info).jobs(Arc::new(ManualJobs::new())).files(Arc::new(ScriptedFiles::new())).build();
        let wake = craft::host::Wake::none();
        let clipboard = craft::platform::clipboard::Clipboard::new(craft::platform::clipboard::SystemClipboard::new());
        let (intake, _) = craft::platform::open::FileIntake::new(wake.clone());
        let watch = craft::platform::watch::FileWatch::new(wake.clone());
        PdfCraftApp::with_host(Arc::new(host), crate::AppServices::new(wake, clipboard, None, None, intake, watch))
    }

    /// The window's close is held, and the quit question asked, while a document has unsaved
    /// changes; a clean one closes.
    #[test]
    fn the_window_close_holds_while_work_is_at_risk_and_closes_when_clean() {
        let mut app = app();
        let bytes = app.session.create_blank(200.0, 300.0, 1).unwrap();
        app.open_bytes(&egui::Context::default(), "a.pdf", None, bytes.to_vec()).unwrap();
        assert_eq!(app.close_requested(&egui::Context::default()), CloseDecision::Close, "nothing to lose");
        assert!(!app.dialogs.is_open::<UnsavedChangesDialog>());
        assert!(app.apply_edit(&egui::Context::default(), pdfcraft_engine::Edit::RotatePages { pages: vec![0], degrees: 90 }));
        assert_eq!(app.close_requested(&egui::Context::default()), CloseDecision::Hold, "unsaved changes hold the close");
        assert!(app.dialogs.is_open::<UnsavedChangesDialog>(), "and the question is asked");
        assert_eq!(app.views.len(), 1);
>>>>>>> v0.23.2
    }
}
