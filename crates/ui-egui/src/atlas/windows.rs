//! Atlas fork: document tabs across several windows. A tab dragged out of its strip, or sent away
//! from its context menu or the Window menu, shows in a window of its own, and a tab dropped on
//! another window joins that window's strip.
//!
//! Every extra window is an egui viewport drawn inside the main window's pass
//! (`show_viewport_immediate`), so one `PdfCraftApp` serves every window. The app fields that are a
//! window's own (its tabs, active tab, mode, dock, split view, dialogs, prompts, notices and title)
//! make up a [`WindowState`]. The app's fields hold the state of the window being drawn
//! ([`PdfCraftApp::current_window`]); every other window's state is parked in its slot (the main
//! window's in `Windows::root`), and [`PdfCraftApp::with_window`] swaps a window's state in for the
//! length of a closure, and back afterwards, also when the closure panics. A document shows in one
//! window at a time, so documents, undo and the Combine files tab (the main window's) need no
//! syncing between windows. App-wide settings (reading colours, units, the theme) are plain app
//! fields, so every window reads the same ones.
//!
//! The framework keys a window's shell (its toasts, dialog host and Tab toggle) by its
//! [`WindowKey`]: the main window keeps `WindowKey::main()` and each other window gets a key of its
//! own (`shell_key`).
//!
//! Changes to the set of windows are queued as [`WindowOp`]s while windows are drawn and applied
//! once per frame, after every window's pass, so no window's state changes under its own pass.
//! Where the desktop tells the app where its windows are (X11, Windows, and the tests' embedded
//! windows), a tab let go over another window joins it; where it doesn't (Wayland), the tab opens
//! a window of its own and the context menu's Move to window moves it instead. A tab dragged past
//! its window's edge leaves at once, in a window that follows the pointer (`tear_off.rs`). Screen
//! positions here are physical pixels, the one unit every monitor shares.
//!
//! The web build has one window: [`PdfCraftApp::windows_supported`] is false there, so none of the
//! extra windows' paths run.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use craft::host::PickId;
use craft::quit::CloseScope;
use craft::ui::contract::{CollectionEvent, DropAt, ListDrag, Props as _, Show as _};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::runtime::env::{Env, WindowKey};
use craft::ui::runtime::windows::{WindowAction, WindowHost};
use craft::ui::tabs::TabStripOutput;
use egui::{Pos2, Rect, Vec2, vec2};
use pdfcraft_engine::DocId;
use serde_json::{Value, json};

use super::tear_off;
use crate::chrome::doc_tabs::StripTab;
use crate::panes::Place;
use crate::{DocView, LeftPanel, Mode, PdfCraftApp, QuickTool, RightPanel};

/// A window: the main window is [`WindowId::ROOT`]; the others count up from 1 for the life of
/// the app (an id is never reused).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub u32);

impl WindowId {
    pub const ROOT: WindowId = WindowId(0);

    /// The egui viewport the window is drawn in.
    pub fn viewport(self) -> egui::ViewportId {
        if self == Self::ROOT { egui::ViewportId::ROOT } else { egui::ViewportId::from_hash_of(("pdfcraft-window", self.0)) }
    }
}

/// Freedesktop app id of every window: the `.desktop` file name and the hicolor icon name, the
/// one the AppImage's launcher entry carries (`pdfcraft_atlas::desktop_entry`).
pub const APP_ID: &str = pdfcraft_atlas::brand::APP_ID;

/// How many windows may be open at once (the main window included).
pub const MAX_WINDOWS: usize = 16;

/// A new window's size when its source window's size is unknown, in points.
const DEFAULT_SIZE: Vec2 = vec2(1440.0, 920.0);
/// Where a window opened from a menu lands relative to the window it came from.
const CASCADE: Vec2 = vec2(40.0, 40.0);
/// Where the pointer holds a tab dropped into empty space: the new window's top-left is this
/// far up and left of it, so the tab lands under the pointer. The tear-off starts there too.
pub(crate) const TAB_GRIP: Vec2 = vec2(90.0, 18.0);
/// How large a window embedded in the main one is, relative to the size a window would get.
const EMBEDDED_SCALE: f32 = 0.6;
/// How far below its strip a tab let go still reorders the strip instead of leaving it, in points.
const DETACH_ZONE: f32 = 40.0;
/// The size of the Pages panel of a window embedded in the main one, in points.
const EMBEDDED_PAGES_SIZE: Vec2 = vec2(200.0, 320.0);

/// The smallest a new window is made, in points: the main window's floor.
fn min_size() -> Vec2 {
    vec2(crate::MIN_WINDOW_SIZE[0], crate::MIN_WINDOW_SIZE[1])
}

/// Declares [`WindowState`] from one list, so a field added to it is also swapped and given its
/// fresh value: the struct, its `Default` (what a new window starts with, the values
/// `PdfCraftApp::with_host` gives those fields) and the swap with the app's fields.
macro_rules! window_state {
    ($($(#[cfg($cfg:meta)])? $field:ident: $ty:ty = $init:expr,)*) => {
        /// The fields of `PdfCraftApp` that are one window's own.
        pub(crate) struct WindowState {
            $($(#[cfg($cfg)])? $field: $ty,)*
            /// The OCR Verify screen shows in this window ([`crate::ocr_verify::OcrVerify::open`]).
            ocr_open: bool,
            /// The mode the OCR Verify screen was shown in, in this window.
            ocr_shown_in: Option<Mode>,
            /// The Combine files tab shows in this window's strip: only the main window's ever does.
            combine_open: bool,
        }

        impl Default for WindowState {
            fn default() -> Self {
                Self { $($(#[cfg($cfg)])? $field: $init,)* ocr_open: false, ocr_shown_in: None, combine_open: false }
            }
        }

        impl WindowState {
            /// Exchange this state with the one the app's fields hold.
            fn swap_with(&mut self, app: &mut PdfCraftApp) {
                $($(#[cfg($cfg)])? std::mem::swap(&mut self.$field, &mut app.$field);)*
                std::mem::swap(&mut self.ocr_open, &mut app.ocr_verify.open);
                std::mem::swap(&mut self.ocr_shown_in, &mut app.ocr_verify.shown_in);
                std::mem::swap(&mut self.combine_open, &mut app.combine_tab.open);
            }
        }
    };
}

window_state! {
    dialogs: craft::ui::dialog::DialogHost = craft::ui::dialog::DialogHost::new(),
    prompts: crate::dialogs::prompts::OpenPrompts = Default::default(),
    preferences: Option<crate::dialogs::preferences::PreferencesSession> = None,
    shortcuts: Option<crate::dialogs::shortcuts::ShortcutsSession> = None,
    panes: crate::panes::Panes = Default::default(),
    dock: Arc<craft::behavior::dock::Workspace<crate::side_panels::PanelId>> =
        Arc::new(crate::side_panels::default_workspace(craft::behavior::DockSide::End)),
    dock_specs: craft::ui::contract::Tracked<crate::side_panels::DockSpecs> = Default::default(),
    dock_shown: craft::ui::contract::Tracked<BTreeSet<craft::ui::docking::PanelKey>> = Default::default(),
    views: Vec<DocView> = Vec::new(),
    tab_groups: Vec<crate::tab_group::TabGroup> = Vec::new(),
    editing_group: Option<crate::tab_group::TabGroupId> = None,
    group_title_draft: String = String::new(),
    rename_draft: Option<crate::rename_ui::RenameDraft> = None,
    active: Option<usize> = None,
    last_frame_active: Option<DocId> = None,
    mode: Mode = Mode::AllTools,
    mode_override: Option<Mode> = None,
    left: LeftPanel = LeftPanel::AllTools,
    last_right: RightPanel = RightPanel::Comments,
    notice_inset: f32 = 0.0,
    toolbar_tools_open: bool = true,
    default_tools_width: f32 = crate::panels::side_panels::TOOLS_WIDTH,
    right_before_read: Option<RightPanel> = None,
    portfolio_initial: Option<(DocId, String)> = None,
    portfolio_seen: Option<DocId> = None,
    portfolio_panel: Option<Option<RightPanel>> = None,
    quick_tool: QuickTool = QuickTool::Select,
    full_screen_tool: Option<QuickTool> = None,
    colour_picks: crate::colour_picker::ColourPicks = Default::default(),
    hotbar: crate::hotbar::Hotbar = Default::default(),
    pending_lock: Option<crate::editing::PendingLock> = None,
    palette_open: bool = false,
    all_tools_expanded: bool = false,
    all_tools_full: bool = false,
    all_tools_query: String = String::new(),
    all_tools_tab: (Option<DocId>, bool) = (None, false),
    #[cfg(not(target_arch = "wasm32"))]
    save_flow: craft::dialogs::save::SaveFlow<DocId> = Default::default(),
    pending_save: Option<crate::editing::save::PendingSave> = None,
    posted_notices: Vec<craft::ui::notices::PostedNotice> = Vec::new(),
    last_edit_refusal: Option<String> = None,
    notices: craft::ui::notices::NoticeCenter = craft::ui::notices::NoticeCenter::new(),
    password_prompt: Option<crate::PasswordPrompt> = None,
    unlock_prompt: Option<crate::UnlockPrompt> = None,
    screen_mode: craft::ui::shell::ScreenMode = Default::default(),
    screen_mode_before_full_screen: craft::ui::shell::ScreenMode = Default::default(),
    close_guard: Option<craft::quit::CloseGuard<DocId>> = None,
    close_guard_dialog: Option<craft::ui::dialog::DialogId> = None,
    props_session: Option<crate::properties_session::Draft> = None,
    summarize_dialog: Option<craft::ui::dialog::DialogId> = None,
    sign_draft: Option<crate::SignDraft> = None,
    ocr_draft: crate::ocr_ui::OcrDraft = Default::default(),
    compare_old: Option<DocId> = None,
    compare_pages: String = String::new(),
    compare: Option<crate::compare_ui::CompareState> = None,
    js_dialog: Option<crate::js_dialogs::JsDialog> = None,
    a11y: crate::a11y_ui::A11yState = Default::default(),
    tags_state: crate::tags_ui::State = Default::default(),
    cert_viewer: Option<crate::sign_ui::CertViewer> = None,
    image_import: Option<crate::create_ui::ImageImport> = None,
    stamp_dialog: Option<crate::stamps_ui::CreateStampDialog> = None,
    page_props_draft: Option<crate::PagePropsDraft> = None,
    delete_pages_draft: Option<crate::DeletePagesDraft> = None,
    form_preview: bool = false,
    window_menu_bar: craft::ui::contract::Tracked<craft::menu::MenuBar> = Default::default(),
    window_title: String = String::new(),
    page_title: String = String::new(),
    marks_preview: Option<crate::marks_ui::MarksPreview> = None,
    attachment_description: Option<(craft::ui::dialog::DialogId, crate::dialogs::attachment_description::AttachmentOpen)> = None,
    comment_props: Option<crate::comment_props::CommentPropsDialog> = None,
    redact_props: Option<crate::RedactPrefs> = None,
    redact_search: crate::RedactSearchDraft = Default::default(),
    redact_search_open: bool = false,
    hidden_draft: Option<crate::HiddenDraft> = None,
    pending_link: Option<crate::PendingLink> = None,
    pending_window: Option<crate::viewer_prefs::PendingWindow> = None,
    pending_remote_link: Option<crate::PendingRemoteLink> = None,
    text_font_page: Option<(DocId, usize)> = None,
    replace_source: Option<Arc<crate::dialogs::page_dialogs::ReplaceSource>> = None,
}

/// A window besides the main one.
struct WindowSlot {
    id: WindowId,
    /// The window's state while it is not the current one (`None` while it is).
    state: Option<WindowState>,
    /// Where and how large the window opens, in screen points; taken when it first shows.
    wanted: Option<(Option<Pos2>, Vec2)>,
    /// Window ▸ Close window asked about its unsaved changes: the window closes once the
    /// questions are answered.
    closing: bool,
}

/// Where a window is on screen, as last seen, for dropping tabs between windows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WindowGeometry {
    /// The desktop said where the window is (or the window is embedded in the main one): the
    /// rectangles below mean something. Without it (Wayland) a tab can't be dropped on the window.
    pub known: bool,
    /// The screen position of the window's (0, 0), in points.
    pub origin: Pos2,
    /// The window's content on screen, in points.
    pub rect: Rect,
    /// The main tab strip, in the window's coordinates.
    pub strip: Option<Rect>,
    /// Each document tab's rect, in the window's coordinates, in strip order.
    pub tabs: Vec<(DocId, Rect)>,
    /// The window has the keyboard focus.
    pub focused: bool,
    /// Physical pixels per point the window was last drawn at: its monitor's scale times the
    /// app's zoom. Multiplying a screen position in points by it gives physical pixels.
    pub ppp: f32,
    /// The desktop reported the window's position (or it is embedded), so it can be moved.
    pub placed: bool,
    /// How far the window's content starts from its outer top-left (the title bar and
    /// borders), in points.
    pub frame: Vec2,
    /// The window is maximized or full screen.
    pub maximized: bool,
    /// The size of the monitor the window is on, in points.
    pub monitor: Option<Vec2>,
}

impl Default for WindowGeometry {
    fn default() -> Self {
        Self {
            known: false,
            origin: Pos2::ZERO,
            rect: Rect::NOTHING,
            strip: None,
            tabs: Vec::new(),
            focused: false,
            ppp: 1.0,
            placed: false,
            frame: Vec2::ZERO,
            maximized: false,
            monitor: None,
        }
    }
}

impl WindowGeometry {
    /// The window's content on screen, in physical pixels.
    pub(crate) fn screen_rect(&self) -> Rect {
        Rect::from_min_max(self.rect.min * self.ppp, self.rect.max * self.ppp)
    }

    /// A physical screen position in the window's own coordinates (points).
    pub(crate) fn local(&self, screen: Pos2) -> Pos2 {
        Pos2::new(screen.x / self.ppp, screen.y / self.ppp) - self.origin.to_vec2()
    }
}

/// A change to the set of windows, queued while windows are drawn and applied after the frame.
#[derive(Clone, Debug, PartialEq)]
pub enum WindowOp {
    /// Move the tab of `doc` out of window `from`: into a new window (`to: None`, placed so the
    /// tab sits at `at`, a screen position in physical pixels, if given), or into window `to` at a
    /// tab index (`None`: after its last tab).
    MoveTab { doc: DocId, from: WindowId, to: Option<(WindowId, Option<usize>)>, at: Option<Pos2> },
    /// Close the window and its tabs (its unsaved-changes questions have been answered).
    Close(WindowId),
    /// Every tab back into the main window.
    MergeAll,
    /// Bring the window to the front.
    Focus(WindowId),
    /// Quit, asking about unsaved changes first (asked from a window that is not the main one).
    Quit,
}

/// The windows: which one the app's fields hold, the others' parked states, and where each one is.
#[derive(Default)]
pub(crate) struct Windows {
    /// The window whose state the app's fields hold.
    current: WindowId,
    /// The window that has the keyboard focus.
    pub(crate) focused: WindowId,
    /// The main window's state while another window is current.
    root: Option<WindowState>,
    /// The other windows, in the order they opened.
    slots: Vec<WindowSlot>,
    /// How many windows have opened besides the main one: the next one's id.
    opened: u32,
    /// Where each window was last seen.
    pub(crate) geometry: BTreeMap<WindowId, WindowGeometry>,
    /// Changes waiting for the end of the frame.
    ops: Vec<WindowOp>,
    /// The window each waiting pick was asked from.
    picks: BTreeMap<PickId, WindowId>,
    /// The icon every window shows (the desktop app sets it).
    icon: Option<Arc<egui::IconData>>,
    /// The strip and tab index a carried tab would land at, which that strip marks.
    pub(crate) carry_target: Option<(WindowId, usize)>,
    /// A window other than the current one holds unsaved work or an OCR review, as of the last
    /// frame (`PdfCraftApp::work_at_risk` reads it).
    risk_elsewhere: bool,
}

impl PdfCraftApp {
    /// Make window `id` the current one: park the current window's state and load `id`'s.
    /// False when there is no such window (nothing changes).
    fn switch_to(&mut self, id: WindowId) -> bool {
        if id == self.windows.current {
            return true;
        }
        if !self.has_window(id) {
            return false;
        }
        let loaded = if id == WindowId::ROOT {
            self.windows.root.take()
        } else {
            self.windows.slots.iter_mut().find(|w| w.id == id).and_then(|w| w.state.take())
        };
        let mut parked = loaded.unwrap_or_default();
        parked.swap_with(self);
        let current = self.windows.current;
        if current == WindowId::ROOT {
            self.windows.root = Some(parked);
        } else if let Some(slot) = self.windows.slots.iter_mut().find(|w| w.id == current) {
            slot.state = Some(parked);
        }
        self.windows.current = id;
        true
    }

    /// Run `f` with window `id`'s state in the app's fields, then put the current window's state
    /// back (also if `f` panics, so the window being drawn keeps its state). `None` when there is
    /// no such window.
    pub fn with_window<R>(&mut self, id: WindowId, f: impl FnOnce(&mut Self) -> R) -> Option<R> {
        let back_to = self.windows.current;
        if !self.switch_to(id) {
            return None;
        }
        let mut guard = WindowGuard { app: self, back_to };
        Some(f(&mut guard))
    }

    /// [`Self::with_window`], in the current window when `id` has gone.
    pub(crate) fn in_window<R>(&mut self, id: WindowId, f: impl FnOnce(&mut Self) -> R) -> R {
        let back_to = self.windows.current;
        self.switch_to(id);
        let mut guard = WindowGuard { app: self, back_to };
        f(&mut guard)
    }

    /// The window whose state the app's fields hold: the one being drawn, or the main window
    /// between frames.
    pub fn current_window(&self) -> WindowId {
        self.windows.current
    }

    /// Whether `id` is an open window.
    pub fn has_window(&self, id: WindowId) -> bool {
        id == WindowId::ROOT || self.windows.slots.iter().any(|w| w.id == id)
    }

    /// Every window, the main one first, then the others in the order they opened.
    pub fn window_ids(&self) -> Vec<WindowId> {
        std::iter::once(WindowId::ROOT).chain(self.windows.slots.iter().map(|w| w.id)).collect()
    }

    /// How many windows are open.
    pub fn window_count(&self) -> usize {
        self.windows.slots.len() + 1
    }

    /// The window that has the keyboard focus (the main window until another one gets it).
    pub fn focused_window(&self) -> WindowId {
        self.windows.focused
    }

    /// Whether a document tab is being dragged, in a strip or carried in a window of its own.
    pub fn tab_drag_in_progress(&self, ctx: &egui::Context) -> bool {
        tear_off::carrying(self) || craft::ui::runtime::drag::active::<ListDrag<StripTab>>(ctx).is_some()
    }

    /// Every window's id and the name in its title (the app's name for a window showing Home).
    pub fn window_titles(&self) -> Vec<(WindowId, String)> {
        let app = pdfcraft_atlas::brand::APP_NAME;
        let suffix = format!(" — {app}");
        let name = |title: &str| {
            let name = title.strip_suffix(suffix.as_str()).unwrap_or(title);
            let name = name.strip_suffix(" •").unwrap_or(name);
            if name.is_empty() { app.to_owned() } else { name.to_owned() }
        };
        self.window_ids().into_iter().map(|id| (id, name(self.state_of(id, |s| s.window_title.as_str(), |a| a.window_title.as_str())))).collect()
    }

    /// The window the tab of `doc` is in.
    pub fn window_of_doc(&self, doc: DocId) -> Option<WindowId> {
        self.window_ids().into_iter().find(|&id| self.views_of(id).iter().any(|v| v.id == doc))
    }

    /// A field of window `id`'s state: `parked` reads a parked window's, `here` the app's fields
    /// for the current window.
    fn state_of<'a, T: ?Sized>(&'a self, id: WindowId, parked: impl Fn(&'a WindowState) -> &'a T, here: impl Fn(&'a Self) -> &'a T) -> &'a T {
        if id == self.windows.current {
            return here(self);
        }
        let state = if id == WindowId::ROOT {
            self.windows.root.as_ref()
        } else {
            self.windows.slots.iter().find(|w| w.id == id).and_then(|w| w.state.as_ref())
        };
        match state {
            Some(state) => parked(state),
            None => here(self),
        }
    }

    /// Window `id`'s tabs; none for a window that isn't open.
    fn views_of(&self, id: WindowId) -> &[DocView] {
        if !self.has_window(id) {
            return &[];
        }
        self.state_of(id, |s| s.views.as_slice(), |a| a.views.as_slice())
    }

    /// Queue a change to the windows; it is applied after this frame's passes.
    pub fn queue_window_op(&mut self, op: WindowOp) {
        self.windows.ops.push(op);
    }

    /// Apply the queued window changes, with the main window's state in the app's fields. Called
    /// after every window's pass; tests call it in place of a frame.
    pub fn apply_window_ops(&mut self, ctx: &egui::Context) {
        self.in_window(WindowId::ROOT, |app| {
            let open = app.window_ids();
            let ops = std::mem::take(&mut app.windows.ops);
            let changed = !ops.is_empty();
            for op in ops {
                match op {
                    WindowOp::MoveTab { doc, from, to, at } => move_tab_to_window(app, ctx, doc, from, to, at),
                    WindowOp::Close(id) => close_window(app, id),
                    WindowOp::MergeAll => merge_all_windows(app),
                    WindowOp::Focus(id) => focus_window(app, ctx, id),
                    WindowOp::Quit => {
                        app.request_quit(ctx);
                    }
                }
            }
            // A window whose last tab was closed from its strip closes too.
            repair_windows(app);
            // A closed window's viewport never shows again: free the thumbnails its Pages panel kept.
            for closed in open.into_iter().filter(|&id| !app.has_window(id)) {
                craft::pages::ui::forget_window_thumbnails(ctx, closed.viewport());
            }
            if changed {
                ctx.request_repaint();
            }
        });
    }

    /// Whether the tab at `index` of the current window may leave it for a new window: any tab
    /// of the main window, and a tab of another window that shows another document too (a
    /// window's only document is the window; drag the window instead).
    pub(crate) fn can_detach(&self, index: usize) -> bool {
        let Some(doc) = self.views.get(index).map(|v| v.id) else { return false };
        Self::windows_supported() && (self.windows.current == WindowId::ROOT || self.views.iter().any(|v| v.id != doc))
    }

    /// Whether any window holds unsaved work (each window's [`Self::first_dirty`]).
    pub fn any_unsaved_work(&mut self) -> bool {
        self.first_dirty().is_some() || unsaved_elsewhere(self)
    }

    /// The icon the other windows show, the main window's.
    pub fn set_window_icon(&mut self, icon: Option<Arc<egui::IconData>>) {
        self.windows.icon = icon;
    }

    /// Whether this build has several windows: the desktop app (the web build has one window).
    pub fn windows_supported() -> bool {
        cfg!(not(target_arch = "wasm32"))
    }
}

/// Puts the window that was current back when dropped (see [`PdfCraftApp::with_window`]).
struct WindowGuard<'a> {
    app: &'a mut PdfCraftApp,
    back_to: WindowId,
}

impl std::ops::Deref for WindowGuard<'_> {
    type Target = PdfCraftApp;
    fn deref(&self) -> &PdfCraftApp {
        self.app
    }
}

impl std::ops::DerefMut for WindowGuard<'_> {
    fn deref_mut(&mut self) -> &mut PdfCraftApp {
        self.app
    }
}

impl Drop for WindowGuard<'_> {
    fn drop(&mut self) {
        if !self.app.switch_to(self.back_to) {
            self.app.switch_to(WindowId::ROOT);
        }
    }
}

/// The framework's key for the current window's shell: its toasts, dialog host and Tab toggle.
pub(crate) fn shell_key(app: &PdfCraftApp) -> WindowKey {
    key_of(app.windows.current)
}

fn key_of(id: WindowId) -> WindowKey {
    if id == WindowId::ROOT { WindowKey::main() } else { WindowKey::new(format!("pdfcraft-window-{}", id.0)) }
}

/// Whether the main window is the current one: what belongs to the app as a whole (the Recovery
/// offer, job progress) shows there.
pub(crate) fn in_main(app: &PdfCraftApp) -> bool {
    app.windows.current == WindowId::ROOT
}

/// Every parked window's tabs: the other windows' while one window's pass runs, the extra
/// windows' between frames.
/// A document split in two panes shows its first tab only.
pub(crate) fn parked_views(app: &PdfCraftApp) -> impl Iterator<Item = &DocView> {
    let slots = app.windows.slots.iter().filter_map(|w| w.state.as_ref());
    app.windows
        .root
        .iter()
        .chain(slots)
        .flat_map(|s| s.views.iter().enumerate().filter(move |(i, v)| !s.views.iter().take(*i).any(|w| w.id == v.id)).map(|(_, v)| v))
}

/// Every tab of every parked window, a document split in two panes once for each pane.
pub(crate) fn parked_tabs(app: &PdfCraftApp) -> impl Iterator<Item = &DocView> {
    let slots = app.windows.slots.iter().filter_map(|w| w.state.as_ref());
    app.windows.root.iter().chain(slots).flat_map(|s| s.views.iter())
}

/// The windows other than the current one.
fn other_windows(app: &PdfCraftApp) -> Vec<WindowId> {
    let current = app.windows.current;
    app.window_ids().into_iter().filter(|&id| id != current).collect()
}

/// Whether a window other than the current one holds unsaved work.
pub(crate) fn unsaved_elsewhere(app: &mut PdfCraftApp) -> bool {
    other_windows(app).into_iter().any(|id| app.with_window(id, |a| a.first_dirty().is_some()).unwrap_or(false))
}

/// Whether a window other than the current one holds unsaved work or an OCR review, as of the
/// last frame.
pub(crate) fn risk_elsewhere(app: &PdfCraftApp) -> bool {
    app.windows.risk_elsewhere
}

/// Whether window `app`'s current window holds an OCR review not accepted or rejected yet.
fn holds_review(app: &PdfCraftApp) -> bool {
    app.views.iter().any(|v| app.ocr_verify.holds_reading_of(v.id))
}

/// Before a quit asks about unsaved work: every tab into the main window, so the questions bring
/// each document forward there. True when the quit was asked in another window: it is queued
/// for the main window instead.
pub(crate) fn gather_for_quit(app: &mut PdfCraftApp) -> bool {
    if app.windows.slots.is_empty() {
        return false;
    }
    if app.windows.current != WindowId::ROOT {
        app.queue_window_op(WindowOp::MergeAll);
        app.queue_window_op(WindowOp::Quit);
        return true;
    }
    let at_risk = other_windows(app).into_iter().any(|id| app.with_window(id, |a| a.first_dirty().is_some() || holds_review(a)).unwrap_or(false));
    if at_risk {
        merge_all_windows(app);
    }
    false
}

/// The unsaved-changes questions of a close ended: a window being closed (Window ▸ Close window)
/// closes once every question was answered, and stays when one was cancelled.
pub(crate) fn close_guard_ended(app: &mut PdfCraftApp, finished: bool) {
    let current = app.windows.current;
    let closing = finished && app.close_guard.as_ref().is_some_and(|g| g.scope() == CloseScope::Close);
    let Some(slot) = app.windows.slots.iter_mut().find(|w| w.id == current && w.closing) else { return };
    slot.closing = false;
    if closing {
        app.queue_window_op(WindowOp::Close(current));
    }
}

/// Window ▸ Close window, from the current window: the main window's close is the app's (with
/// its quit questions); another window asks about its unsaved changes first.
pub(crate) fn request_close_window(app: &mut PdfCraftApp, ctx: &egui::Context) {
    let current = app.windows.current;
    if current == WindowId::ROOT {
        let _ = WindowHost::of(ctx).act(egui::ViewportId::ROOT, WindowAction::Close);
        ctx.request_repaint();
        return;
    }
    if let Some(i) = app.views.iter().position(|v| app.ocr_verify.holds_reading_of(v.id)) {
        app.hold_close_for_ocr_review(i);
        return;
    }
    let mut dirty: Vec<DocId> = Vec::new();
    for (i, view) in app.views.iter().enumerate() {
        if app.has_unsaved_work(i) && !dirty.contains(&view.id) {
            dirty.push(view.id);
        }
    }
    if dirty.is_empty() {
        app.queue_window_op(WindowOp::Close(current));
        return;
    }
    if let Some(slot) = app.windows.slots.iter_mut().find(|w| w.id == current) {
        slot.closing = true;
    }
    app.begin_close(ctx, CloseScope::Close, dirty);
}

/// The desktop's close button on a window other than the main one: like
/// [`request_close_window`], and the window stays until its questions are answered.
fn guard_close_window(app: &mut PdfCraftApp, ctx: &egui::Context) {
    if app.windows.current == WindowId::ROOT || !ctx.input(|i| i.viewport().close_requested()) {
        return;
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
    request_close_window(app, ctx);
}

/// The Window menu's commands: whether `id` may run in the current window.
pub(crate) fn command_enabled(app: &PdfCraftApp, id: &str) -> bool {
    match id {
        "window.move_tab_new" => app.active.is_some_and(|i| app.can_detach(i)) && app.window_count() < MAX_WINDOWS,
        "window.merge_all" => app.window_count() > 1,
        "window.close" => PdfCraftApp::windows_supported(),
        _ => true,
    }
}

/// The Window menu's commands, in the current window.
pub(crate) fn run_command(app: &mut PdfCraftApp, ctx: &egui::Context, id: &str) {
    match id {
        "window.move_tab_new" => {
            if let Some((_, doc)) = app.active_ids() {
                let from = app.windows.current;
                app.queue_window_op(WindowOp::MoveTab { doc, from, to: None, at: None });
            }
        }
        "window.merge_all" => app.queue_window_op(WindowOp::MergeAll),
        "window.close" => request_close_window(app, ctx),
        _ => {}
    }
}

/// The tab context menu's window rows for the tab with view key `tab`: Move to new window, and
/// Move to window with the other windows. The move it asks for, if one was picked.
pub(crate) fn tab_menu(app: &PdfCraftApp, ui: &mut egui::Ui, tab: u64) -> Option<WindowOp> {
    if !PdfCraftApp::windows_supported() {
        return None;
    }
    let index = app.tab_with_key(tab)?;
    let doc = app.views.get(index)?.id;
    let from = app.windows.current;
    let mut op = None;
    let room = app.window_count() < MAX_WINDOWS;
    if MenuItem::new("Move to new window".to_owned()).enabled(app.can_detach(index) && room).show(ui).ran {
        op = Some(WindowOp::MoveTab { doc, from, to: None, at: None });
    }
    let others: Vec<(WindowId, String)> = app.window_titles().into_iter().filter(|(id, _)| *id != from).collect();
    if !others.is_empty() {
        Menu::submenu_row_enabled(ui, "Move to window".to_owned(), true, |ui, _| {
            for (id, title) in &others {
                if MenuItem::new(title.clone()).show(ui).ran {
                    op = Some(WindowOp::MoveTab { doc, from, to: Some((*id, None)), at: None });
                }
            }
        });
    }
    op
}

/// A drop on one of the current window's strips whose tabs are another window's: they join
/// this window's main strip at the gap (`keys` are the strip's items in display order). Other
/// events go on.
pub(crate) fn foreign_drop<'k, E>(
    app: &mut PdfCraftApp,
    mut keys: impl Iterator<Item = &'k StripTab>,
    event: CollectionEvent<StripTab, E>,
) -> Option<CollectionEvent<StripTab, E>> {
    let CollectionEvent::Dropped { at: DropAt::Gap { insert, .. }, payload, .. } = &event else { return Some(event) };
    let Some(drag) = payload.get::<ListDrag<StripTab>>() else { return Some(event) };
    let current = app.windows.current;
    let foreign: Vec<(DocId, WindowId)> = drag
        .keys
        .iter()
        .filter_map(|key| match key {
            StripTab::View(key) if app.tab_with_key(*key).is_none() => foreign_doc(app, *key),
            _ => None,
        })
        .collect();
    if foreign.is_empty() {
        return Some(event);
    }
    // Before the tab after the gap; at the end before a group pill without tabs or Combine files.
    let index = match keys.nth(*insert) {
        Some(StripTab::View(key)) => app.tab_with_key(*key),
        Some(StripTab::Group(group)) => app.views.iter().position(|v| v.group == Some(*group)),
        _ => None,
    };
    for (doc, from) in foreign {
        app.queue_window_op(WindowOp::MoveTab { doc, from, to: Some((current, index)), at: None });
    }
    None
}

/// The document and window of the view with key `key`, in a window other than the current one.
fn foreign_doc(app: &PdfCraftApp, key: u64) -> Option<(DocId, WindowId)> {
    other_windows(app).into_iter().find_map(|id| app.views_of(id).iter().find(|v| v.pane.key == key).map(|v| (v.id, id)))
}

/// Called with each tab strip of the current window once it is shown: records where the main
/// strip and its tabs are, starts the tear-off of a tab dragged out of the window, marks where
/// a carried tab would land, and handles a tab let go where no strip took it.
pub(crate) fn strip_shown(app: &mut PdfCraftApp, ui: &egui::Ui, place: Place, output: &TabStripOutput<StripTab>) {
    if !PdfCraftApp::windows_supported() {
        return;
    }
    let ctx = ui.ctx().clone();
    let current = app.windows.current;
    let doc_of = |app: &PdfCraftApp, key: &StripTab| match key {
        StripTab::View(key) => app.tab_with_key(*key).and_then(|i| app.views.get(i)).map(|v| v.id),
        _ => None,
    };
    if place == Place::Main {
        let tabs: Vec<(DocId, Rect)> = output.tab_rects.iter().filter_map(|(key, rect)| Some((doc_of(app, key)?, *rect))).collect();
        let geometry = app.windows.geometry.entry(current).or_default();
        geometry.strip = Some(output.response.response.rect);
        geometry.tabs = tabs;
        // Escape while a tab of this window is carried puts it back (the window it is carried in
        // never has the keyboard). The press the drag began with may hold the key itself, so a
        // held Escape counts too.
        if let Some(torn) = app.atlas.tear_off.as_mut()
            && torn.source == current
            && (craft::ui::runtime::keys::with_window_intents(&ctx, false, |w| w.take_exact(&craft::behavior::Intent::Cancel))
                || craft::ui::runtime::keys::down(&ctx).contains(&craft::keymap::Key::Escape))
        {
            torn.escape = true;
        }
        if let Some((target, index)) = app.windows.carry_target
            && target == current
        {
            paint_gap(ui, output, index);
        }
    }
    // A tab of this strip dragged out of the window leaves it now, in a window of its own.
    if let Some(drag) = craft::ui::runtime::drag::active::<ListDrag<StripTab>>(&ctx)
        && let Some(doc) = doc_of(app, &drag.grabbed)
        && let StripTab::View(key) = drag.grabbed
        && let Some(index) = app.tab_with_key(key)
        && let Some(local) = ctx.input(|i| i.pointer.latest_pos())
    {
        let tab = output.tab_rects.iter().find(|(k, _)| *k == drag.grabbed).map(|(_, r)| *r);
        if tear_off::begin(app, &ctx, doc, index, tab, local) {
            craft::ui::runtime::drag::cancel(&ctx, craft::behavior::CancelReason::Removed);
        }
    }
    if let Some(torn) = &output.torn_off {
        let pointer = torn.pointer;
        let Some(doc) = doc_of(app, &torn.grabbed) else { return };
        let Some(index) = app.views.iter().position(|v| v.id == doc) else { return };
        let_go(app, place, output, doc, index, pointer);
    }
}

/// A tab of the current window's strip at `place` let go at `local` where no strip or pane took
/// it: onto another window's strip at the gap under the pointer (anywhere else in that window,
/// after its last tab), back into its strip when just below it, otherwise into a window of its
/// own where it was let go.
fn let_go(app: &mut PdfCraftApp, place: Place, output: &TabStripOutput<StripTab>, doc: DocId, index: usize, local: Pos2) {
    let current = app.windows.current;
    let screen = screen_pos(app, local);
    if let Some(screen) = screen
        && let Some(target) = window_under(app, screen, current)
    {
        let at = tear_off::strip_under(app, screen, current)
            .filter(|(id, _)| *id == target)
            .map(|(_, at)| at)
            .or_else(|| drop_index_in(app, target, screen));
        app.queue_window_op(WindowOp::MoveTab { doc, from: current, to: Some((target, at)), at: None });
        return;
    }
    let strip = output.response.response.rect;
    if local.y >= strip.bottom() && local.y <= strip.bottom() + DETACH_ZONE && strip.x_range().contains(local.x) {
        let tabs = app.tabs_in(place);
        let to = output
            .tab_rects
            .iter()
            .filter(|(key, rect)| matches!(key, StripTab::View(k) if app.tab_with_key(*k).is_some_and(|i| i != index)) && rect.center().x < local.x)
            .count();
        app.move_tab_in_strip(index, &tabs, to);
        return;
    }
    if app.can_detach(index) {
        app.queue_window_op(WindowOp::MoveTab { doc, from: current, to: None, at: screen });
    }
}

/// The gap a carried tab would land in, marked in the accent colour: before the tab at `index`
/// of the strip's document tabs, or after the last.
fn paint_gap(ui: &egui::Ui, output: &TabStripOutput<StripTab>, index: usize) {
    let tabs: Vec<Rect> = output.tab_rects.iter().filter(|(key, _)| matches!(key, StripTab::View(_))).map(|(_, rect)| *rect).collect();
    let strip = output.response.response.rect;
    let x = match (tabs.get(index), tabs.last()) {
        (Some(tab), _) => tab.left(),
        (None, Some(last)) => last.right(),
        (None, None) => strip.left() + 2.0,
    };
    let [r, g, b, a] = Env::of(ui).tokens.color.accent.solid.0;
    let colour = egui::Color32::from_rgba_unmultiplied(r, g, b, a);
    let top = tabs.first().map_or(strip.top(), |t| t.top());
    let bottom = tabs.first().map_or(strip.bottom(), |t| t.bottom());
    ui.painter().with_clip_rect(strip.expand(2.0)).line_segment([egui::pos2(x, top), egui::pos2(x, bottom)], egui::Stroke::new(2.0, colour));
}

/// `local`, a position in the current window, on screen in physical pixels; `None` where the
/// desktop keeps the window's place to itself.
pub(crate) fn screen_pos(app: &PdfCraftApp, local: Pos2) -> Option<Pos2> {
    let geometry = app.windows.geometry.get(&app.windows.current).filter(|g| g.known)?;
    Some((geometry.origin + local.to_vec2()) * geometry.ppp)
}

/// The window under the physical screen position `screen` other than `except`: the focused one
/// if it is there (windows may overlap), otherwise the newest.
pub(crate) fn window_under(app: &PdfCraftApp, screen: Pos2, except: WindowId) -> Option<WindowId> {
    let candidates =
        || app.windows.geometry.iter().rev().filter(|(id, g)| **id != except && app.has_window(**id) && g.known && g.screen_rect().contains(screen));
    candidates().find(|(_, g)| g.focused).or_else(|| candidates().next()).map(|(id, _)| *id)
}

/// Where a tab dropped at the screen position `screen` lands in window `target`: before the
/// first tab whose centre is right of the pointer when the pointer is in the strip, after the
/// last tab when it is elsewhere in the window.
pub(crate) fn drop_index_in(app: &PdfCraftApp, target: WindowId, screen: Pos2) -> Option<usize> {
    let geometry = app.windows.geometry.get(&target)?;
    let local = geometry.local(screen);
    let strip = geometry.strip?;
    if !strip.contains(local) {
        return None;
    }
    Some(geometry.tabs.iter().filter(|(_, r)| r.center().x < local.x).count())
}

/// A window for `views` (one document's tabs), laid out like window `from` (the same mode, panels
/// and dock), at `at` (a physical screen position the tab is dropped at) or a little below and to
/// the right of `from`.
fn open_window_with(app: &mut PdfCraftApp, views: Vec<DocView>, from: WindowId, at: Option<Pos2>) {
    let layout = app.with_window(from, |a| (a.mode, a.left, a.all_tools_expanded, a.dock.clone()));
    let (mode, left, all_tools_expanded, dock) = layout.unwrap_or_else(|| (app.mode, app.left, app.all_tools_expanded, app.dock.clone()));
    let source = app.windows.geometry.get(&from).filter(|g| g.known);
    // A window taken from a maximized one is smaller than its monitor, and `at` is in physical
    // pixels (the new window has no scale yet: the source's is the best guess).
    let size = source.map_or(DEFAULT_SIZE, tear_off::new_window_size).max(min_size());
    let ppp = source.map_or(1.0, |g| g.ppp);
    let pos = at.map(|p| Pos2::new(p.x / ppp, p.y / ppp) - TAB_GRIP).or_else(|| source.map(|g| g.rect.min + CASCADE));
    app.windows.opened = app.windows.opened.saturating_add(1);
    let id = WindowId(app.windows.opened);
    // Taken from a maximized window, it opens maximized on the monitor it was dropped on.
    let pos = tear_off::opening(app, id, from, at, size, pos);
    let state = WindowState {
        views,
        active: Some(0),
        mode,
        left,
        all_tools_expanded,
        dock,
        notices: craft::ui::notices::NoticeCenter::new().window(key_of(id)),
        ..WindowState::default()
    };
    app.windows.slots.push(WindowSlot { id, state: Some(state), wanted: Some((pos, size)), closing: false });
    app.windows.focused = id;
}

/// Take the tabs of `doc` out of window `from` (the document stays open): they join the main
/// strip of the window they go to, and leave their tab group behind.
fn take_views(app: &mut PdfCraftApp, doc: DocId, from: WindowId) -> Vec<DocView> {
    app.with_window(from, |a| {
        let Some(first) = a.views.iter().position(|v| v.id == doc) else { return Vec::new() };
        let active_key = a.active.and_then(|i| a.views.get(i)).filter(|v| v.id != doc).map(|v| v.pane.key);
        let (mut taken, kept): (Vec<DocView>, Vec<DocView>) = std::mem::take(&mut a.views).into_iter().partition(|v| v.id == doc);
        a.views = kept;
        a.active = match active_key.and_then(|key| a.tab_with_key(key)) {
            Some(i) => Some(i),
            None if a.views.is_empty() => None,
            None => Some(first.min(a.views.len() - 1)),
        };
        for view in &mut taken {
            view.pane.place = Place::Main;
            view.group = None;
        }
        taken
    })
    .unwrap_or_default()
}

/// `WindowOp::MoveTab`: see there. A window other than the main one closes when its last tab
/// leaves it.
fn move_tab_to_window(
    app: &mut PdfCraftApp,
    ctx: &egui::Context,
    doc: DocId,
    from: WindowId,
    to: Option<(WindowId, Option<usize>)>,
    at: Option<Pos2>,
) {
    if let Some((target, _)) = to
        && (target == from || !app.has_window(target))
    {
        return;
    }
    if to.is_none() {
        // Checked before the tab leaves its window, so a refusal changes nothing.
        if app.window_count() >= MAX_WINDOWS {
            app.notify("Too many windows are open. Close one first.");
            return;
        }
        let may_leave = app.with_window(from, |a| a.views.iter().position(|v| v.id == doc).is_some_and(|i| a.can_detach(i)));
        if !may_leave.unwrap_or(false) {
            return;
        }
    }
    let views = take_views(app, doc, from);
    if views.is_empty() {
        return;
    }
    match to {
        None => open_window_with(app, views, from, at),
        Some((target, index)) => {
            app.with_window(target, |a| {
                let i = index.map_or(a.views.len(), |i| i.min(a.views.len()));
                let count = views.len();
                for (k, view) in views.into_iter().enumerate() {
                    a.views.insert(i + k, view);
                }
                a.active = Some(i + count - 1);
            });
            focus_window(app, ctx, target);
        }
    }
    if from != WindowId::ROOT && from != app.windows.current && app.views_of(from).is_empty() {
        close_window(app, from);
    }
}

/// Close window `id` with its tabs. The main window, and the window being drawn, cannot be closed
/// this way (the main window closes with the app, through its quit questions).
fn close_window(app: &mut PdfCraftApp, id: WindowId) {
    if id == WindowId::ROOT || id == app.windows.current {
        return;
    }
    app.with_window(id, |a| {
        for i in (0..a.views.len()).rev() {
            a.close_tab(i);
        }
    });
    app.windows.slots.retain(|w| w.id != id);
    app.windows.geometry.remove(&id);
    app.windows.picks.retain(|_, w| *w != id);
    if app.windows.focused == id {
        app.windows.focused = WindowId::ROOT;
    }
}

/// Every tab back into the main window, after its own tabs, in window order; the other windows
/// close. Runs with the main window current (otherwise it is queued).
fn merge_all_windows(app: &mut PdfCraftApp) {
    if app.windows.current != WindowId::ROOT {
        app.queue_window_op(WindowOp::MergeAll);
        return;
    }
    let first_merged = app.views.len();
    for slot in std::mem::take(&mut app.windows.slots) {
        if let Some(mut state) = slot.state {
            for view in &mut state.views {
                view.pane.place = Place::Main;
                view.group = None;
            }
            app.views.append(&mut state.views);
        }
        app.windows.geometry.remove(&slot.id);
    }
    app.windows.picks.clear();
    if app.active.is_none() && !app.combine_showing() && first_merged < app.views.len() {
        app.active = Some(first_merged);
    }
    app.windows.focused = WindowId::ROOT;
}

/// Bring window `id` to the front.
fn focus_window(app: &mut PdfCraftApp, ctx: &egui::Context, id: WindowId) {
    if !app.has_window(id) {
        return;
    }
    app.windows.focused = id;
    ctx.send_viewport_cmd_to(id.viewport(), egui::ViewportCommand::Focus);
}

/// Windows whose last tab went (closed from its strip) close; a window that has gone no longer
/// has the focus.
fn repair_windows(app: &mut PdfCraftApp) {
    let current = app.windows.current;
    let empty: Vec<WindowId> =
        app.windows.slots.iter().filter(|w| w.id != current && w.state.as_ref().is_some_and(|s| s.views.is_empty())).map(|w| w.id).collect();
    for id in empty {
        close_window(app, id);
    }
    if !app.has_window(app.windows.focused) {
        app.windows.focused = WindowId::ROOT;
    }
}

/// Note where window `id` is and whether it has the focus. `embedded` is the window's rect in
/// the main window when it is drawn inside it (tests, and backends without several windows).
fn track_window(app: &mut PdfCraftApp, id: WindowId, ctx: &egui::Context, embedded: Option<Rect>) {
    let (inner, outer, focused, maximized, monitor) = ctx.input(|i| {
        let v = i.viewport();
        (v.inner_rect, v.outer_rect, v.focused, v.maximized == Some(true) || v.fullscreen == Some(true), v.monitor_size)
    });
    let root = app.windows.geometry.get(&WindowId::ROOT);
    let (root_origin, root_ppp) = root.map_or((Pos2::ZERO, ctx.pixels_per_point()), |g| (g.origin, g.ppp));
    let geometry = app.windows.geometry.entry(id).or_default();
    geometry.maximized = maximized;
    geometry.monitor = monitor;
    match (embedded, inner) {
        (Some(rect), _) => {
            geometry.known = true;
            geometry.placed = true;
            geometry.origin = root_origin;
            geometry.rect = rect.translate(root_origin.to_vec2());
            geometry.ppp = root_ppp;
        }
        (None, Some(rect)) if rect.is_finite() => {
            geometry.known = true;
            geometry.placed = true;
            geometry.origin = rect.min;
            geometry.rect = rect;
            geometry.ppp = ctx.pixels_per_point();
            geometry.frame = outer.filter(|o| o.is_finite()).map_or(Vec2::ZERO, |o| (rect.min - o.min).max(Vec2::ZERO));
        }
        // Only the main window's place may be unknown and still count: embedded windows are
        // placed in its coordinates. (On Wayland the desktop keeps every window's place to
        // itself: the main window counts, its coordinates are its own, and the other windows stay
        // unknown, so no tab is dropped on the wrong one.)
        (None, None) if id == WindowId::ROOT => {
            geometry.known = true;
            // Where the other windows are drawn inside this one, they can be put anywhere in it.
            geometry.placed = ctx.embed_viewports();
            geometry.origin = Pos2::ZERO;
            geometry.rect = ctx.content_rect();
            geometry.ppp = ctx.pixels_per_point();
        }
        _ => {
            geometry.known = false;
            geometry.placed = false;
        }
    }
    if let Some(focused) = focused {
        geometry.focused = focused;
        if focused && !ctx.embed_viewports() {
            app.windows.focused = id;
        }
    }
}

/// The settings a window other than the main one opens with (`wanted` on its first show).
fn window_builder(app: &PdfCraftApp, title: &str, wanted: Option<(Option<Pos2>, Vec2)>) -> egui::ViewportBuilder {
    let mut builder = egui::ViewportBuilder::default().with_title(title).with_app_id(APP_ID).with_min_inner_size(min_size()).with_drag_and_drop(true);
    if let Some(icon) = &app.windows.icon {
        builder = builder.with_icon(icon.clone());
    }
    if let Some((pos, size)) = wanted {
        builder = builder.with_inner_size(size).with_active(true);
        if let Some(pos) = pos {
            builder = builder.with_position(pos);
        }
    }
    builder
}

/// After the main window's pass: where it is, every other window's pass, the carried tab, and
/// the window changes the passes asked for.
pub(crate) fn after_main_pass(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    track_window(app, WindowId::ROOT, &ctx, None);
    if PdfCraftApp::windows_supported() {
        show_child_windows(app, &ctx);
    }
    tear_off::follow(app, &ctx);
    super::page_drop::apply(app, &ctx);
    app.apply_window_ops(&ctx);
    let at_risk = other_windows(app).into_iter().any(|id| app.with_window(id, |a| a.first_dirty().is_some() || holds_review(a)).unwrap_or(false));
    app.windows.risk_elsewhere = at_risk;
}

/// Draw the windows besides the main one, each as an egui viewport with its state loaded for the
/// length of its pass.
fn show_child_windows(app: &mut PdfCraftApp, ctx: &egui::Context) {
    let embedded = ctx.embed_viewports();
    let ids: Vec<WindowId> = app.windows.slots.iter().map(|w| w.id).collect();
    for id in ids {
        let Some(slot) = app.windows.slots.iter_mut().find(|w| w.id == id) else { continue };
        let title = slot
            .state
            .as_ref()
            .map(|s| s.window_title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| pdfcraft_atlas::brand::APP_NAME.to_owned());
        let viewport = id.viewport();
        if embedded {
            // No windows here (tests; a backend without them): an egui window inside the main
            // one, at the place and a fraction of the size a window would get, so the main
            // window's strip stays reachable.
            let (pos, size) = slot.wanted.unwrap_or((None, DEFAULT_SIZE));
            let mut window = egui::Window::new(title).id(egui::Id::unique(viewport)).default_size(size * EMBEDDED_SCALE).collapsible(false);
            if let Some(pos) = pos {
                window = window.default_pos(pos);
            }
            // A carried tab's window follows the pointer (a movable window would put itself back
            // where it was).
            if let Some(pos) = tear_off::embedded_pos(app, id) {
                window = window.current_pos(pos).movable(false).constrain_to(ctx.content_rect());
            }
            app.with_window(id, |app| {
                window.show(ctx, |ui| window_pass(app, id, ui, true));
            });
        } else {
            let wanted = slot.wanted.take();
            let builder = tear_off::builder(app, id, window_builder(app, &title, wanted));
            app.with_window(id, |app| {
                ctx.show_viewport_immediate(viewport, builder, |ui, class| {
                    window_pass(app, id, ui, matches!(class, egui::ViewportClass::EmbeddedWindow))
                });
            });
        }
    }
}

/// One window's pass: where it is, its share of the frame's logic, and its contents.
fn window_pass(app: &mut PdfCraftApp, id: WindowId, ui: &mut egui::Ui, embedded: bool) {
    let ctx = ui.ctx().clone();
    track_window(app, id, &ctx, embedded.then(|| ui.max_rect()));
    if embedded {
        draw_embedded_window(app, ui);
        return;
    }
    window_logic(app, &ctx);
    // The control channel acts on the window with the focus between frames and shows the main
    // window: this pass takes no screenshot.
    let control = app.control.take();
    app.window_ui(ui);
    app.control = control;
}

/// A window's share of the frame's logic, the part the main window runs in its `logic`: its close
/// button, its portfolios, its active document's scripts, the input its tabs may take, the field
/// edits it waits on and a Rename… brought back for one of its documents.
fn window_logic(app: &mut PdfCraftApp, ctx: &egui::Context) {
    guard_close_window(app, ctx);
    app.present_portfolios(ctx);
    if let Some((_, id)) = app.active_ids() {
        let out = app.session.take_js_output(id);
        app.handle_js(ctx, id, out);
    }
    app.script_tick(ctx);
    let blocked = app.modal_open() || app.palette_open || !ctx.input(|i| i.focused);
    let (active, tool) = (app.active, app.quick_tool);
    for (index, view) in app.views.iter_mut().enumerate() {
        let shut = blocked || active != Some(index);
        view.session.objects.set_input_blocked(shut);
        if shut {
            view.left_screen();
        }
        if shut && matches!(tool, QuickTool::EditText | QuickTool::AddText) {
            view.cancel_pointer_gestures(ctx);
        }
    }
    app.process_pending_edits(ctx);
    app.reopen_returned_rename(ctx);
}

/// What a window drawn inside the main one shows (tests; egui's fallback where a backend has no
/// windows): its tab strip, so tabs can be dragged to and from it, the active document's name,
/// its Pages panel when that is the panel it shows, so thumbnails can be dragged out of it, and
/// its dialogs. The full contents would repeat the main window's fixed widget ids in one
/// viewport, which egui refuses.
fn draw_embedded_window(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let name = app.active.and_then(|i| crate::canvas::tab_label(app, i));
    let brand = pdfcraft_atlas::brand::APP_NAME;
    app.window_title = name.as_deref().map_or_else(|| brand.to_owned(), |name| format!("{name} — {brand}"));
    crate::chrome::doc_tabs::strip(app, ui, Place::Main);
    ui.label(name.unwrap_or_default());
    if app.right() == Some(RightPanel::Pages) {
        embedded_pages_panel(app, ui);
    }
    ui.allocate_space(ui.available_size());
    crate::dialogs::show(app, ui);
}

/// The Pages panel of a window drawn inside the main one, in a column at its left: going to a
/// page and the panel's edits work as in the dock.
fn embedded_pages_panel(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    // A room of its own, clipped: an egui window grows with what it holds, and the thumbnails
    // take the height they need.
    let (rect, _) = ui.allocate_exact_size(EMBEDDED_PAGES_SIZE, egui::Sense::hover());
    let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    panel.set_clip_rect(rect.intersect(ui.clip_rect()));
    let result = crate::panels::pages::body(app, &mut panel);
    if let Some(edit) = result.edit {
        app.apply_edit(ui.ctx(), edit);
    }
    if let (Some(crate::panels::Nav::Page(page)), Some(view)) = (result.nav, app.active.and_then(|i| app.views.get_mut(i))) {
        view.go_to_page(page);
    }
}

/// The window a pick was asked from takes its answer.
pub(crate) fn note_pick(app: &mut PdfCraftApp, id: PickId) {
    let current = app.windows.current;
    app.windows.picks.insert(id, current);
}

/// The window pick `id` was asked from (the current window when it has gone).
pub(crate) fn pick_window(app: &mut PdfCraftApp, id: PickId) -> WindowId {
    app.windows.picks.remove(&id).filter(|w| app.has_window(*w)).unwrap_or(app.windows.current)
}

/// The window an open asked from `window` finishes in: that one, or the current window when it
/// has gone.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn open_target(app: &PdfCraftApp, window: WindowId) -> WindowId {
    if app.has_window(window) { window } else { app.windows.current }
}

/// The window other than the current one showing the file at `path`, brought to the front.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn window_showing(app: &mut PdfCraftApp, path: &str) -> Option<WindowId> {
    let shows = |v: &DocView| app.session.get(v.id).and_then(|d| d.path.as_deref()).is_some_and(|p| crate::same_file(p, path));
    let window = other_windows(app).into_iter().find(|&id| app.views_of(id).iter().any(shows))?;
    app.queue_window_op(WindowOp::Focus(window));
    Some(window)
}

/// Settle a pending preSign step in the window of its document, where the Sign dialog that may
/// still use it opens (the current window once the document has closed).
pub(crate) fn settle_presign(app: &mut PdfCraftApp, ctx: &egui::Context) {
    let Some((doc, _)) = app.presign else { return };
    let window = app.window_of_doc(doc).unwrap_or(app.windows.current);
    app.in_window(window, |a| a.settle_presign(ctx));
}

/// A Rename… brought back for a document in another window waits for that window's pass.
pub(crate) fn rename_belongs_elsewhere(app: &PdfCraftApp) -> bool {
    let returned = app.rename_returned.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    returned.as_ref().is_some_and(|draft| !app.views.iter().any(|v| v.id == draft.id) && parked_views(app).any(|v| v.id == draft.id))
}

/// The Combine files tab is the main window's: asked for from another window, it shows there.
/// True when it was opened there.
pub(crate) fn combine_in_main(app: &mut PdfCraftApp) -> bool {
    if app.windows.current == WindowId::ROOT {
        return false;
    }
    app.with_window(WindowId::ROOT, |a| a.open_combine_tab());
    app.queue_window_op(WindowOp::Focus(WindowId::ROOT));
    true
}

/// The reading colours reach the documents of every other window too (each window's tabs).
pub(crate) fn reading_colors_elsewhere(app: &mut PdfCraftApp, colors: pdfcraft_render::ReadingColors) {
    for id in other_windows(app) {
        app.with_window(id, |a| {
            for i in 0..a.views.len() {
                if a.session.set_reading_colors(a.views[i].id, colors) {
                    a.views[i].invalidate_content();
                }
            }
        });
    }
}

/// The control channel's list of windows: each one's id, title, focus and tabs.
pub(crate) fn control_windows(app: &PdfCraftApp) -> Value {
    let windows: Vec<Value> = app
        .window_titles()
        .into_iter()
        .map(|(id, title)| {
            let tabs: Vec<Value> = app
                .views_of(id)
                .iter()
                .filter_map(|v| app.session.get(v.id).map(|d| json!({ "doc": v.id.0, "name": d.name, "dirty": d.dirty })))
                .collect();
            json!({ "id": id.0, "title": title, "focused": app.windows.focused == id, "tabs": tabs })
        })
        .collect();
    Value::Array(windows)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PDF: &[u8] = include_bytes!("../../tests/data/form.pdf");

    fn app_with(names: &[&str]) -> PdfCraftApp {
        let mut app = PdfCraftApp::for_unit_tests();
        for name in names {
            app.open_bytes(&egui::Context::default(), name, None, PDF.to_vec()).unwrap();
        }
        app
    }

    fn names(app: &PdfCraftApp) -> Vec<String> {
        app.views.iter().filter_map(|v| app.session.get(v.id)).map(|d| d.name.clone()).collect()
    }

    #[test]
    fn swapping_a_state_twice_changes_nothing() {
        let mut app = app_with(&["a.pdf", "b.pdf"]);
        app.mode = Mode::Read;
        app.all_tools_query = "find".into();
        let mut other = WindowState::default();
        other.swap_with(&mut app);
        assert!(app.views.is_empty());
        assert_eq!(app.mode, Mode::AllTools);
        assert_eq!(other.views.len(), 2);
        assert_eq!(other.all_tools_query, "find");
        other.swap_with(&mut app);
        assert_eq!(app.views.len(), 2);
        assert_eq!(app.mode, Mode::Read);
        assert_eq!(app.all_tools_query, "find");
    }

    #[test]
    fn a_tab_moves_into_a_new_window_and_back() {
        let mut app = app_with(&["a.pdf", "b.pdf", "c.pdf"]);
        let ctx = egui::Context::default();
        let b = app.views[1].id;
        app.active = Some(1);
        app.queue_window_op(WindowOp::MoveTab { doc: b, from: WindowId::ROOT, to: None, at: None });
        app.apply_window_ops(&ctx);
        assert_eq!(app.window_count(), 2);
        assert_eq!(names(&app), ["a.pdf", "c.pdf"]);
        assert_eq!(app.active, Some(1), "the tab after the one that left is active");
        let second = app.window_ids()[1];
        assert_eq!(app.window_of_doc(b), Some(second));
        assert_eq!(app.with_window(second, |a| (names(a), a.active)), Some((vec!["b.pdf".to_owned()], Some(0))));
        assert_eq!(app.current_window(), WindowId::ROOT, "the main window is current again");
        assert_eq!(app.session.docs().len(), 3, "the document is still open");
        // Back to the main window, in front of a.pdf.
        app.queue_window_op(WindowOp::MoveTab { doc: b, from: second, to: Some((WindowId::ROOT, Some(0))), at: None });
        app.apply_window_ops(&ctx);
        assert_eq!(app.window_count(), 1, "the window left without tabs closed");
        assert_eq!(names(&app), ["b.pdf", "a.pdf", "c.pdf"]);
        assert_eq!(app.active, Some(0));
        assert_eq!(app.session.docs().len(), 3);
    }

    #[test]
    fn the_only_tab_of_a_second_window_stays_but_the_main_windows_last_tab_may_leave() {
        let mut app = app_with(&["a.pdf"]);
        let ctx = egui::Context::default();
        let a = app.views[0].id;
        assert!(app.can_detach(0));
        app.queue_window_op(WindowOp::MoveTab { doc: a, from: WindowId::ROOT, to: None, at: None });
        app.apply_window_ops(&ctx);
        assert_eq!(app.window_count(), 2);
        assert!(app.views.is_empty() && app.active.is_none(), "the main window shows Home");
        let second = app.window_ids()[1];
        assert_eq!(app.with_window(second, |a| a.can_detach(0)), Some(false));
        app.queue_window_op(WindowOp::MoveTab { doc: a, from: second, to: None, at: None });
        app.apply_window_ops(&ctx);
        assert_eq!(app.window_count(), 2, "nothing happened");
        assert_eq!(app.window_of_doc(a), Some(second));
    }

    #[test]
    fn closing_a_window_closes_its_documents_and_merging_brings_every_tab_home() {
        let mut app = app_with(&["a.pdf", "b.pdf", "c.pdf"]);
        let ctx = egui::Context::default();
        let (b, c) = (app.views[1].id, app.views[2].id);
        app.queue_window_op(WindowOp::MoveTab { doc: b, from: WindowId::ROOT, to: None, at: None });
        app.queue_window_op(WindowOp::MoveTab { doc: c, from: WindowId::ROOT, to: None, at: None });
        app.apply_window_ops(&ctx);
        assert_eq!(app.window_count(), 3);
        let ids = app.window_ids();
        app.queue_window_op(WindowOp::Close(ids[1]));
        app.apply_window_ops(&ctx);
        assert_eq!(app.window_count(), 2);
        assert!(app.session.get(b).is_none(), "b.pdf closed with its window");
        assert_eq!(app.closed_tabs.len(), 0, "a document without a path leaves no reopen entry");
        app.queue_window_op(WindowOp::MergeAll);
        app.apply_window_ops(&ctx);
        assert_eq!(app.window_count(), 1);
        assert_eq!(names(&app), ["a.pdf", "c.pdf"]);
        assert_eq!(app.active, Some(0), "the main window's own active tab stays active");
        assert_eq!(app.session.docs().len(), 2);
    }

    #[test]
    fn with_window_restores_the_current_window_after_a_panic() {
        let mut app = app_with(&["a.pdf", "b.pdf"]);
        let ctx = egui::Context::default();
        let b = app.views[1].id;
        app.queue_window_op(WindowOp::MoveTab { doc: b, from: WindowId::ROOT, to: None, at: None });
        app.apply_window_ops(&ctx);
        let second = app.window_ids()[1];
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            app.with_window(second, |a| {
                assert_eq!(a.current_window(), second);
                panic!("inside");
            })
        }));
        assert!(result.is_err());
        assert_eq!(app.current_window(), WindowId::ROOT);
        assert_eq!(names(&app), ["a.pdf"]);
        assert_eq!(app.with_window(second, |a| names(a)), Some(vec!["b.pdf".to_owned()]));
        assert_eq!(app.with_window(WindowId(99), |_| ()), None, "no such window");
    }

    #[test]
    fn a_window_under_a_point_is_found_by_its_last_known_place() {
        let mut app = app_with(&["a.pdf"]);
        let ctx = egui::Context::default();
        app.windows.geometry.insert(
            WindowId::ROOT,
            WindowGeometry { known: true, origin: Pos2::ZERO, rect: Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0)), ..Default::default() },
        );
        let a = app.views[0].id;
        app.queue_window_op(WindowOp::MoveTab { doc: a, from: WindowId::ROOT, to: None, at: None });
        app.apply_window_ops(&ctx);
        let second = app.window_ids()[1];
        app.windows.geometry.insert(
            second,
            WindowGeometry {
                known: true,
                origin: Pos2::new(1200.0, 100.0),
                rect: Rect::from_min_size(Pos2::new(1200.0, 100.0), vec2(800.0, 600.0)),
                strip: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 38.0))),
                tabs: vec![(a, Rect::from_min_size(Pos2::new(50.0, 4.0), vec2(180.0, 30.0)))],
                ..Default::default()
            },
        );
        assert_eq!(screen_pos(&app, Pos2::new(10.0, 20.0)), Some(Pos2::new(10.0, 20.0)));
        assert_eq!(window_under(&app, Pos2::new(1300.0, 120.0), WindowId::ROOT), Some(second));
        assert_eq!(window_under(&app, Pos2::new(1300.0, 120.0), second), None, "the dragged-from window never counts");
        assert_eq!(window_under(&app, Pos2::new(3000.0, 120.0), WindowId::ROOT), None);
        // In the strip: before the tab whose centre is right of the pointer; past it: after.
        assert_eq!(drop_index_in(&app, second, Pos2::new(1260.0, 120.0)), Some(0));
        assert_eq!(drop_index_in(&app, second, Pos2::new(1400.0, 120.0)), Some(1));
        assert_eq!(drop_index_in(&app, second, Pos2::new(1400.0, 400.0)), None, "below the strip: after the last tab");
        let unknown = WindowGeometry { rect: Rect::from_min_size(Pos2::ZERO, vec2(5000.0, 5000.0)), ..Default::default() };
        app.windows.geometry.insert(second, unknown);
        assert_eq!(window_under(&app, Pos2::new(3000.0, 120.0), WindowId::ROOT), None, "a window of unknown place never matches");
    }
}
