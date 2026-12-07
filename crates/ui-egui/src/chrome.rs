//! Window composition: the shell's title bar, mode bar, view rail, dock and page area.

<<<<<<< HEAD
use craft_ui::panes::{Rail, RailItem, RailRequest};
use egui::{Align, Color32, CornerRadius, Layout, Pos2, Rect, Sense, Stroke, vec2};
=======
use craft::behavior::IconId;
use craft::keymap::CommandRef;
use craft::menu::ThemeChoice;
use craft::theme::ModeChoice;
use craft::ui::buttons::{Button, IconButton};
use craft::ui::contract::{Bind, Outcome as _, Props as _, Show as _, ShowContainer as _};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::popover::DropVeil;
use craft::ui::runtime::env::WindowKey;
use craft::ui::shell::{AppShell, Slot, TitleBar};
>>>>>>> v0.23.2

use crate::panes::Place;
use crate::{PdfCraftApp, side_panels};

pub(crate) mod doc_tabs;
mod mode_bar;
pub(crate) mod view_rail;

pub(crate) const HOME_ICON: &str = "home";

<<<<<<< HEAD
/// Whether AppKit lays the traffic lights out from the right end of the title bar, or `None` when
/// no window can say yet. It does when the system language is right-to-left, whatever PdfCraft's
/// own interface language is, so the window is asked rather than the interface language
/// (Apple: `NSWindow.windowTitlebarLayoutDirection`, for apps with controls under the title bar).
#[cfg(target_os = "macos")]
fn mac_lights_on_right() -> Option<bool> {
    use objc2_app_kit::{NSApplication, NSUserInterfaceLayoutDirection};
    // AppKit's window list is only for the main thread (where egui runs).
    let mtm = objc2::MainThreadMarker::new()?;
    let window = NSApplication::sharedApplication(mtm).windows().firstObject()?;
    Some(window.windowTitlebarLayoutDirection() == NSUserInterfaceLayoutDirection::RightToLeft)
}

#[cfg(not(target_os = "macos"))]
fn mac_lights_on_right() -> Option<bool> {
    None
}

/// Draw the window's tab strip: home and open controls, shrinkable and scrollable document tabs with drag
/// reordering, and platform window controls.
pub fn tab_strip(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    // macOS: the strip is the 28 pt title bar, so the traffic lights are centred in it; tabs and
    // buttons shrink to keep a margin above and below.
    let mac = cfg!(target_os = "macos") && app.integrated_titlebar;
    if mac && app.titlebar_lights_right.is_none() {
        app.titlebar_lights_right = mac_lights_on_right();
    }
    // With the lights at the right (a right-to-left system language), the strip is the mirror
    // image of the usual one: Home beside the lights, the tabs and Open after it, and the
    // Discord, shortcuts and theme buttons at the far end.
    let mirrored = mac && app.titlebar_lights_right == Some(true);
    let (left, right) = match (mac, mirrored) {
        (true, false) => (MAC_CONTENT_LEFT as i8, 10),
        (true, true) => (10, MAC_CONTENT_LEFT as i8),
        (false, _) => (8, 10),
    };
    let (row, far_end) = if mirrored {
        (Layout::right_to_left(Align::Center), Layout::left_to_right(Align::Center))
    } else {
        (Layout::left_to_right(Align::Center), Layout::right_to_left(Align::Center))
    };
    let (tab_h, button) = if mac { (MAC_TITLE_BAR - 2.0, 24.0) } else { (TAB_HEIGHT, STRIP_BUTTON) };
    egui::Panel::top("tab_strip")
        .exact_size(if mac { MAC_TITLE_BAR } else { TAB_STRIP })
        .frame(egui::Frame::NONE.fill(t.titlebar).inner_margin(egui::Margin { left, right, top: 0, bottom: 0 }))
        .show(ui, |ui| {
            let full = ui.max_rect();
            app.panes.main_strip = Some(full);
            let drag = ui.interact(full, ui.scope_id().with("titledrag"), Sense::click_and_drag());
            if drag.drag_started() {
                window_controls::desktop_grab(ui.ctx(), egui::ViewportCommand::StartDrag);
            }
            if drag.double_clicked() {
                let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
            }
            // GNOME on Wayland: the strip is the header bar, with the window buttons at its ends.
            let fullscreen = ui.ctx().input(|i| i.viewport().fullscreen.unwrap_or(false));
            let controls = app
                .window_controls
                .clone()
                .filter(|_| app.draws_window_frame() && !fullscreen)
                .unwrap_or_else(|| window_controls::Layout { left: Vec::new(), right: Vec::new() });
            ui.allocate_ui_with_layout(ui.available_size_before_wrap(), row, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if !controls.left.is_empty() {
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        window_controls::buttons(ui, &controls.left);
                    });
                    ui.add_space(window_controls::SIDE_GAP - 4.0);
                }
                if icons::button(ui, "house", button, app.active.is_none() && !app.combine_showing(), tl!("Home")).clicked() {
                    app.active = None;
                    app.combine_tab.focused = false;
                }
                // Keep the two icon buttons and three gaps outside the scrolling tabs.
                let controls_width = 2.0 * button + 50.0 + window_controls::width(&controls.right);
                // Open stays in sight after the tabs: its icon, text and padding, and the gaps around it.
                let open_width = ui.fonts_mut(|f| f.layout_no_wrap(tl!("Open").into(), theme::medium(13.0), t.text).size().x) + 38.0 + 12.0;
                let mut tabs_width = (ui.available_width() - controls_width - open_width).max(0.0);
                // Tabs shrink to share the strip (names end in "…") and scroll only once they reach
                // their narrowest; then arrows either side say so and step through them.
                let mut natural: Vec<f32> = Vec::with_capacity(app.views.len() + 1);
                // (The main pane's tabs: split view's second pane has a strip of its own.)
                for i in app.tabs_in(Place::Main) {
                    if let Some(name) = crate::canvas::tab_label(app, i) {
                        natural.push(tab_natural_width(ui, &t, &name));
                    }
                }
                // The Combine files tab is the main window's (M14).
                let combine_here = app.combine_tab.open && app.current_window() == crate::WindowId::ROOT;
                if combine_here {
                    natural.push(tab_natural_width(ui, &t, tl!("Combine files")));
                }
                let gap = ui.spacing().item_spacing.x;
                let overflow = tabs_overflow(&natural, tabs_width, gap, TAB_MIN_WIDTH);
                if overflow {
                    tabs_width = (tabs_width - 2.0 * (TAB_ARROW + gap)).max(0.0);
                }
                let cap = tab_cap(&natural, tabs_width, gap, TAB_MIN_WIDTH);
                // Where the tabs were scrolled to last frame, and how far they can go.
                let scroll_id = ui.scope_id().with("tab_scroll");
                let (offset, max_offset) = ui.data(|d| d.get_temp::<(f32, f32)>(scroll_id)).unwrap_or((0.0, 0.0));
                let scroll_left = |ui: &mut egui::Ui| overflow && arrow(ui, "chevron-left", offset > 0.5, tl!("Scroll tabs left"));
                let scroll_right = |ui: &mut egui::Ui| overflow && arrow(ui, "chevron-right", offset < max_offset - 0.5, tl!("Scroll tabs right"));
                // The arrows keep their sides: the one laid out first is at the row's start.
                let (mut left_clicked, mut right_clicked) = (false, false);
                if mirrored {
                    right_clicked = scroll_right(ui);
                } else {
                    left_clicked = scroll_left(ui);
                }
                // Keyed by document, not index: a tab dragged past the active one moves it without
                // the strip jumping to it.
                let state = (app.active_ids().map(|(_, id)| id), app.views.len(), app.combine_showing());
                let changed = ui.data_mut(|data| {
                    let id = ui.scope_id().with("active_tab");
                    let changed = data.get_temp::<(Option<pdfcraft_engine::DocId>, usize, bool)>(id) != Some(state);
                    data.insert_temp(id, state);
                    changed
                });
                // Mirrored, the tabs' reading start is the scroll area's far end: the strip goes
                // there once when it starts to scroll, and the active tab is brought back in view.
                let start_id = scroll_id.with("reading_start");
                let (start, started) = mirrored_start(mirrored, max_offset, ui.data(|d| d.get_temp::<bool>(start_id)).unwrap_or(false));
                ui.data_mut(|d| d.insert_temp(start_id, started));
                let changed = changed || start.is_some();
                let mut action = None;
                let mut close = None;
                // The pointer's x while a tab is dragged, for scrolling at the strip's edges.
                let mut drag_x = None;
                let show_tabs = |ui: &mut egui::Ui| {
                    ui.style_mut().always_scroll_the_only_direction = true;
                    let mut area = egui::ScrollArea::horizontal().id_salt("document_tabs").max_width(tabs_width).auto_shrink([true, true]);
                    if let Some(x) = ui.data_mut(|d| d.remove_temp::<f32>(scroll_id.with("to"))).or(start) {
                        area = area.horizontal_scroll_offset(x);
                    }
                    let out = area.show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            // Each document tab's index and rect, and the one being dragged
                            // (with whether it was just released).
                            let mut slots = Vec::with_capacity(app.views.len());
                            let mut dragged = None;
                            // Mirrored, the tabs read from the right: the first is beside Home.
                            let mut order = app.tabs_in(Place::Main);
                            if mirrored {
                                order.reverse();
                                if combine_here {
                                    combine_tab(app, ui, &t, cap, tab_h, changed);
                                }
                            }
                            for i in order {
                                let Some(doc) = app.session.get(app.views[i].id) else { continue };
                                let Some(name) = crate::canvas::tab_label(app, i) else { continue };
                                let dirty = doc.dirty;
                                // A tab showing the document's title names its file on hover.
                                let file = (name != doc.name).then_some(doc.name.as_str());
                                let response = tab(
                                    ui,
                                    TabSpec {
                                        id: ui.scope_id().with(("document-tab", app.views[i].id)),
                                        theme: &t,
                                        icon: "file-text",
                                        name: &name,
                                        file,
                                        dirty,
                                        active: app.pane_front(Place::Main) == Some(i),
                                        index: i,
                                        cap,
                                        height: tab_h,
                                        draggable: true,
                                    },
                                    &mut close,
                                );
                                slots.push((i, response.rect));
                                if response.dragged() || response.drag_stopped() {
                                    dragged = Some((i, response.drag_stopped()));
                                }
                                if changed && app.active == Some(i) && !app.combine_showing() {
                                    response.scroll_to_me(Some(Align::Center));
                                }
                                response.context_menu(|ui| tab_menu(app, ui, i, &mut action));
                                // Double-clicking the tab's name renames its file, as in Finder and File Explorer.
                                if response.double_clicked() && cfg!(not(target_arch = "wasm32")) && doc.path.is_some() {
                                    action = Some(crate::tab_context::Action::Rename(app.views[i].id));
                                }
                                if response.clicked() {
                                    app.active = Some(i);
                                }
                                // A middle click closes the tab, as in Acrobat and browsers (#1853);
                                // unsaved changes ask first, as the close button does.
                                if response.middle_clicked() {
                                    close = Some(i);
                                }
                            }
                            // Where the tabs are, for a tab dragged here from another window (M14).
                            let tab_rects: Vec<(pdfcraft_engine::DocId, Rect)> =
                                slots.iter().filter_map(|(i, r)| app.views.get(*i).map(|v| (v.id, *r))).collect();
                            app.note_strip_geometry(full, tab_rects);
                            let span = slots.first().map_or(ui.max_rect().y_range(), |(_, r)| r.y_range());
                            let clip = ui.clip_rect();
                            let gap = ui.spacing().item_spacing.x;
                            // The line marking the gap a tab lands in. In front of the first tab the gap
                            // lies outside the scroll area's clip rect (#2225): keep the whole line
                            // inside it.
                            let mark = |ui: &egui::Ui, x: f32| {
                                let x = x.clamp(clip.left() + 1.0, (clip.right() - 1.0).max(clip.left() + 1.0));
                                ui.painter().vline(x, span.shrink(4.0), Stroke::new(2.0, t.accent));
                            };
                            // A tab from another window held over this strip: mark where it lands.
                            let current = app.current_window();
                            if let Some(drag) = &app.tab_drag
                                && drag.from != current
                                && !drag.cancelled
                                && let Some((window, index)) = drag.over
                                && window == current
                                && let Some(x) = drop_marker(&slots, usize::MAX, index.unwrap_or(slots.len()), gap)
                            {
                                mark(ui, x);
                            }
                            // Dragging a tab moves it (#1537): a line marks the gap it will land
                            // in, and releasing the button drops it there. Over split view's other
                            // pane, or the right half of a page area that isn't split, a hint shows
                            // where it goes instead (`crate::panes`). Past the strip's detach zone
                            // (M14) releasing opens the tab in a window of its own, or adds it to the
                            // PdfCraft window under the pointer; Escape cancels the drag.
                            if let Some((from, released)) = dragged
                                && let Some(doc) = app.views.get(from).map(|v| v.id)
                                && let Some(p) = ui.ctx().pointer_latest_pos().or_else(|| {
                                    // Released over another window: the pointer position of that
                                    // frame is gone with the pointer (see `TabDrag::pointer`), so
                                    // the release counts where the drag was last seen.
                                    let last = app.tab_drag.as_ref().filter(|d| d.doc == doc && d.from == current).map(|d| d.pointer);
                                    ui.ctx().pointer_interact_pos().or(last)
                                })
                            {
                                let cancelled =
                                    app.tab_drag.as_ref().is_some_and(|d| d.cancelled) || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
                                let outside = !full.expand2(vec2(0.0, TAB_DETACH_DISTANCE)).contains(p);
                                let screen = app.screen_pos(p);
                                let over = if outside {
                                    screen.and_then(|s| app.window_under(s, current)).map(|w| (w, screen.and_then(|s| app.drop_index_in(w, s))))
                                } else {
                                    None
                                };
                                // Split view's places in this window, unless another window is under the pointer.
                                let pane = Some(app.drop_target(p, Place::Main)).filter(|target| over.is_none() && *target != TabDrop::Strip);
                                let to = drop_index(&slots, from, p.x);
                                if released {
                                    app.tab_drag = None;
                                    if !cancelled && close.is_none() && action.is_none() {
                                        match (pane, over) {
                                            (Some(target), _) => app.drop_tab(from, target),
                                            _ if !outside => app.move_tab_in_strip(from, &slots, to),
                                            (None, Some((window, index))) => {
                                                app.queue_window_op(crate::WindowOp::MoveTab {
                                                    doc,
                                                    from: current,
                                                    to: Some((window, index)),
                                                    at: None,
                                                });
                                            }
                                            (None, None) if app.can_detach(from) => {
                                                app.queue_window_op(crate::WindowOp::MoveTab { doc, from: current, to: None, at: screen });
                                            }
                                            (None, None) => {}
                                        }
                                    }
                                } else {
                                    let outside = outside && pane.is_none();
                                    app.tab_drag = Some(crate::windows::TabDrag { doc, from: current, pointer: p, over, outside, cancelled });
                                    if cancelled {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
                                    } else if let Some(target) = pane {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                                        app.panes.drop_hint = app.drop_hint_rect(target);
                                    } else if !outside {
                                        drag_x = Some(p.x);
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                                        if let Some(x) = drop_marker(&slots, from, to, gap) {
                                            mark(ui, x);
                                        }
                                    } else {
                                        // Detaching, or joining another window: no marker here, and a
                                        // badge at the pointer says what releasing does.
                                        ui.ctx().set_cursor_icon(if over.is_some() { egui::CursorIcon::Copy } else { egui::CursorIcon::Grabbing });
                                        // Atlas fork: where windows can be placed, the tab leaves now, in a window that follows the pointer.
                                        let tab = slots.iter().find(|(i, _)| *i == from).map(|(_, r)| *r);
                                        if over.is_none() && app.can_detach(from) && !crate::atlas::tear_off::begin(app, ui.ctx(), doc, from, tab, p)
                                        {
                                            let name = crate::canvas::tab_label(app, from).unwrap_or_default();
                                            detach_badge(ui, &t, p, &name);
                                        }
                                    }
                                    ui.ctx().request_repaint();
                                }
                            }
                            if let Some(i) = close
                                && let Some(view) = app.views.get(i)
                            {
                                action.get_or_insert(Action::Close(view.view_key()));
                            }
                            if let Some(action) = action {
                                app.tab_action(action);
                            }
                            if !mirrored && combine_here {
                                combine_tab(app, ui, &t, cap, tab_h, changed);
                            }
                        });
                    });
                    let max = (out.content_size.x - out.inner_rect.width()).max(0.0);
                    ui.data_mut(|d| d.insert_temp(scroll_id, (out.state.clamped_offset().x, max)));
                    // The strip just started to scroll: the next frame takes it to its reading start.
                    if mirrored_start(mirrored, max, started).0.is_some() {
                        ui.ctx().request_repaint();
                    }
                    // A tab dragged to either edge of a strip that scrolls brings the hidden tabs in.
                    if let Some(x) = drag_x
                        && max > 0.0
                    {
                        let step = if x < out.inner_rect.left() + TAB_DRAG_EDGE {
                            -TAB_DRAG_STEP
                        } else if x > out.inner_rect.right() - TAB_DRAG_EDGE {
                            TAB_DRAG_STEP
                        } else {
                            0.0
                        };
                        if step != 0.0 {
                            ui.data_mut(|d| d.insert_temp(scroll_id.with("to"), (out.state.clamped_offset().x + step).clamp(0.0, max)));
                            ui.ctx().request_repaint();
                        }
                    }
                };
                if mirrored {
                    // egui scrolls only content that runs left to right, so mirrored the tabs sit in
                    // a box that runs that way, exactly as wide as they are, beside Home.
                    let width = tabs_shown_width(&natural, cap, gap).min(tabs_width);
                    ui.allocate_ui_with_layout(vec2(width, ui.available_height()), Layout::left_to_right(Align::Center), show_tabs);
                } else {
                    ui.scope(show_tabs);
                }
                if mirrored {
                    left_clicked = scroll_left(ui);
                } else {
                    right_clicked = scroll_right(ui);
                }
                let mut scroll_to = None;
                if left_clicked {
                    scroll_to = Some((offset - (TAB_MIN_WIDTH + gap)).max(0.0));
                }
                if right_clicked {
                    scroll_to = Some((offset + TAB_MIN_WIDTH + gap).min(max_offset));
                }
                if let Some(x) = scroll_to {
                    ui.data_mut(|d| d.insert_temp(scroll_id.with("to"), x));
                    ui.ctx().request_repaint();
                }
                ui.add_space(4.0);
                let tip = crate::commands::command_tip(ui.ctx(), tl!("Open a PDF ({key})"), "file.open");
                if widgets::ghost_button_sized(ui, "plus", tl!("Open"), tab_h).on_hover_text(tip).clicked() {
                    app.open_dialog();
                }
                ui.with_layout(far_end, |ui| {
                    if !controls.right.is_empty() {
                        // Laid out left to right inside the right-to-left run, so they read in
                        // the desktop's order.
                        let size = egui::vec2(window_controls::width(&controls.right) - window_controls::SIDE_GAP, window_controls::BUTTON);
                        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            window_controls::buttons(ui, &controls.right);
                        });
                        ui.add_space(window_controls::SIDE_GAP - 4.0);
                    }
                    if icons::button(ui, "settings", button, false, tl!("Preferences")).clicked() {
                        app.execute("app.preferences");
                    }
                    let (icon, label) = match app.theme_preference {
                        ThemePreference::System => ("monitor", tl!("Use system setting")),
                        ThemePreference::Light => ("sun", tl!("Light gray")),
                        ThemePreference::Dark => ("moon", tl!("Dark gray")),
                    };
                    let tip = format!("{}: {label}", tl!("Display theme"));
                    let response = icons::button(ui, icon, button, false, &tip);
                    // A click cycles System, Light, Dark; a right-click opens the menu.
                    if response.clicked() {
                        app.execute(match app.theme_preference {
                            ThemePreference::System => "view.theme.light",
                            ThemePreference::Light => "view.theme.dark",
                            ThemePreference::Dark => "view.theme.system",
                        });
                    }
                    egui::Popup::context_menu(&response).id(response.id.with("theme_menu")).show(|ui| appearance_menu(app, ui));
                    if icons::button(ui, "circle-help", button, false, tl!("Keyboard shortcuts")).clicked() {
                        app.dialog = Some(Dialog::Shortcuts);
                    }
                });
            });
        });
}

/// The Combine files tab, when it is open: after the document tabs in reading order (drawn first
/// when they read from the right). Its index can't clash with theirs.
fn combine_tab(app: &mut PdfCraftApp, ui: &mut egui::Ui, t: &Tokens, cap: Option<f32>, height: f32, changed: bool) {
    if !app.combine_tab.open {
        return;
    }
    let mut close = None;
    let response = tab(
        ui,
        TabSpec {
            id: ui.scope_id().with("combine-tab"),
            theme: t,
            icon: "files",
            name: tl!("Combine files"),
            file: None,
            dirty: false,
            active: app.combine_showing(),
            index: usize::MAX,
            cap,
            height,
            draggable: false,
        },
        &mut close,
    );
    if changed && app.combine_showing() {
        response.scroll_to_me(Some(Align::Center));
    }
    if response.clicked() {
        app.open_combine_tab();
    }
    // A middle click closes it too, as it does a document tab (#1853).
    if close.is_some() || response.middle_clicked() {
        app.close_combine_tab();
    }
}

/// The right-click menu on the title bar's theme button.
fn appearance_menu(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    if ui.button(tl!("Appearance settings…")).clicked() {
        app.dialog = Some(Dialog::Preferences);
        ui.close();
    }
}

/// A document tab's right-click menu, in any strip: the choice is left in `action`.
fn tab_menu(app: &PdfCraftApp, ui: &mut egui::Ui, index: usize, action: &mut Option<Action>) {
    let Some(view) = app.views.get(index) else { return };
    let (tab, id) = (view.view_key(), view.id);
    if ui.button(tl!("Close Tab")).clicked() {
        *action = Some(Action::Close(tab));
        ui.close();
    }
    if ui.add_enabled(!app.closed_tabs.is_empty(), egui::Button::new(tl!("Reopen Closed Tab"))).clicked() {
        *action = Some(Action::Reopen);
        ui.close();
    }
    ui.separator();
    // Split view (view.split-window).
    if ui.button(tl!("Split right")).clicked() {
        *action = Some(Action::Split { tab, down: false });
        ui.close();
    }
    if ui.button(tl!("Split down")).clicked() {
        *action = Some(Action::Split { tab, down: true });
        ui.close();
    }
    ui.separator();
    let reveal = cfg!(not(target_arch = "wasm32")) && app.session.get(id).is_some_and(|d| d.path.is_some());
    let label = if cfg!(target_os = "macos") { tl!("Reveal in Finder") } else { tl!("Reveal in File Explorer") };
    if ui.add_enabled(reveal, egui::Button::new(label)).clicked() {
        *action = Some(Action::Reveal(id));
        ui.close();
    }
    if ui.add_enabled(reveal, egui::Button::new(tl!("Rename…"))).clicked() {
        *action = Some(Action::Rename(id));
        ui.close();
    }
    // Several windows (M14): the same moves as dragging the tab out of the strip or onto another
    // window (the way where the desktop keeps the windows' places to itself, as Wayland does).
    if PdfCraftApp::windows_supported() {
        ui.separator();
        let room = app.window_count() < crate::windows::MAX_WINDOWS;
        if ui.add_enabled(app.can_detach(index) && room, egui::Button::new(tl!("Move to new window"))).clicked() {
            *action = Some(Action::Detach(id));
            ui.close();
        }
    }
    let current = app.current_window();
    let others: Vec<(crate::WindowId, String)> = app.window_titles().into_iter().filter(|(w, _)| *w != current).collect();
    if !others.is_empty() {
        ui.menu_button(tl!("Move to window"), |ui| {
            for (window, title) in &others {
                if ui.button(title).clicked() {
                    *action = Some(Action::MoveTo(id, *window));
                    ui.close();
                }
            }
        });
    }
}

/// A tab of `place`'s strip (its tabs `slots`) being dragged (`dragged`: its index, and whether it
/// was let go this frame). It moves the tab along the strip (#1537): a line marks the gap it will
/// land in, and letting go drops it there. Over the right half of a page area that isn't split, or
/// over split view's other pane, a hint shows where it would go instead, and letting go puts it
/// there (`crate::panes`). `busy` is a close or menu choice this frame, which wins. Returns the
/// pointer's x while the tab moves along the strip, for scrolling at the strip's edges.
fn tab_drag(
    app: &mut PdfCraftApp,
    ui: &egui::Ui,
    slots: &[(usize, Rect)],
    dragged: Option<(usize, bool)>,
    place: Place,
    busy: bool,
    mirrored: bool,
) -> Option<f32> {
    let (from, released) = dragged?;
    let pos = ui.ctx().pointer_latest_pos()?;
    match app.drop_target(pos, place) {
        TabDrop::Strip => {
            let x = pos.x;
            // Reading order, with x flipped when the tabs read from the right.
            let slots = reading_order(slots, mirrored);
            let flip = |x: f32| if mirrored { -x } else { x };
            let to = drop_index(&slots, from, flip(x));
            if released {
                if !busy {
                    app.move_tab_in_strip(from, &slots, to);
                }
                return None;
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if let Some(marker) = drop_marker(&slots, from, to, ui.spacing().item_spacing.x).map(flip) {
                let t = Tokens::get(ui.ctx());
                let span = slots.first().map_or(ui.max_rect().y_range(), |(_, r)| r.y_range());
                // In front of the first tab the gap lies outside the scroll area's clip rect
                // (#2225): keep the whole line inside it.
                let clip = ui.clip_rect();
                let marker = marker.clamp(clip.left() + 1.0, (clip.right() - 1.0).max(clip.left() + 1.0));
                ui.painter().vline(marker, span.shrink(4.0), Stroke::new(2.0, t.accent));
            }
            Some(x)
        }
        target => {
            if !released {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                app.panes.drop_hint = app.drop_hint_rect(target);
            } else if !busy {
                app.drop_tab(from, target);
            }
            None
        }
    }
}

/// The tab strip of split view's second pane, in `strip`: its tabs share the width (no scrolling),
/// and are clicked, closed, moved along and dragged to the other pane as in the main strip.
pub(crate) fn pane_tab_strip(app: &mut PdfCraftApp, ui: &mut egui::Ui, strip: Rect, place: Place) {
    let t = Tokens::get(ui.ctx());
    ui.painter().rect_filled(strip, 0.0, t.titlebar);
    ui.painter().hline(strip.x_range(), strip.bottom() - 0.5, Stroke::new(1.0, t.divider));
    let tabs = app.tabs_in(place);
    let front = app.pane_front(place);
    let inner = Rect::from_min_max(strip.min + vec2(6.0, 2.0), strip.max - vec2(6.0, 0.0));
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Max)).id_salt(("tab-row", place)));
    row.spacing_mut().item_spacing.x = 4.0;
    let natural: Vec<f32> = tabs.iter().filter_map(|&i| crate::canvas::tab_label(app, i)).map(|name| tab_natural_width(&row, &t, &name)).collect();
    let cap = tab_cap(&natural, row.available_width(), 4.0, TAB_MIN_WIDTH);
    let mut close = None;
    let mut action = None;
    let mut slots = Vec::with_capacity(tabs.len());
    let mut dragged = None;
    for &i in &tabs {
        let Some(view) = app.views.get(i) else { continue };
        let Some(doc) = app.session.get(view.id) else { continue };
        let Some(name) = crate::canvas::tab_label(app, i) else { continue };
        let dirty = doc.dirty;
        let file = (name != doc.name).then(|| doc.name.clone());
        let id = row.scope_id().with(("pane-tab", view.view_key()));
        let spec = TabSpec {
            id,
            theme: &t,
            icon: "file-text",
            name: &name,
            file: file.as_deref(),
            dirty,
            active: front == Some(i),
            index: i,
            cap,
            height: inner.height(),
            draggable: true,
        };
        let response = tab(&mut row, spec, &mut close);
        slots.push((i, response.rect));
        if response.dragged() || response.drag_stopped() {
            dragged = Some((i, response.drag_stopped()));
        }
        response.context_menu(|ui| tab_menu(app, ui, i, &mut action));
        if response.clicked() {
            app.active = Some(i);
            app.combine_tab.focused = false;
        }
        // A middle click closes the tab, as in the main strip (#1853).
        if response.middle_clicked() {
            close = Some(i);
        }
    }
    tab_drag(app, &row, &slots, dragged, place, close.is_some() || action.is_some(), false);
    if let Some(i) = close
        && let Some(view) = app.views.get(i)
    {
        action.get_or_insert(Action::Close(view.view_key()));
    }
    if let Some(action) = action {
        app.tab_action(action);
    }
}

/// A tab's chrome around its name: the icon on the left, the close button on the right.
const TAB_CHROME: f32 = 64.0;
/// The narrowest a tab shrinks to before the strip scrolls: room for most of a name.
const TAB_MIN_WIDTH: f32 = 180.0;
/// The arrows either side of tabs that don't fit.
const TAB_ARROW: f32 = 24.0;

/// Whether tabs of `natural` widths, `gap` apart, are wider than `budget` even at `min` each.
fn tabs_overflow(natural: &[f32], budget: f32, gap: f32, min: f32) -> bool {
    let narrowest: f32 = natural.iter().map(|w| w.min(min)).sum();
    narrowest + gap * natural.len().saturating_sub(1) as f32 > budget
}

/// How close to either end of a scrolling strip a dragged tab scrolls it, and how far per frame.
const TAB_DRAG_EDGE: f32 = 24.0;
const TAB_DRAG_STEP: f32 = 8.0;
/// How far above or below the strip a dragged tab is still reordered; past it (or past the
/// window's sides) releasing detaches the tab into its own window (M14). Wide enough that a
/// sloppy reorder never detaches.
const TAB_DETACH_DISTANCE: f32 = 40.0;

/// A badge at the pointer while a tab is dragged past the strip: the window icon and the tab's
/// name, saying that releasing opens the document in a window of its own. Drawn on the tooltip
/// layer, kept inside the window (outside it nothing can be drawn).
fn detach_badge(ui: &mut egui::Ui, t: &Tokens, pointer: Pos2, name: &str) {
    // Laid out left to right like the tab's own label; epaint orders right-to-left runs.
    let label = crate::bidi::layout_ltr(ui, tab_name(name), theme::regular(13.0), t.text);
    let size = vec2(label.size().x + 44.0, 28.0);
    let screen = ui.ctx().content_rect();
    let min = (pointer + vec2(14.0, 14.0)).min(screen.max - size - vec2(4.0, 4.0)).max(screen.min);
    let rect = Rect::from_min_size(min, size);
    let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("document-tab-detach-badge"));
    let mut badge = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(rect));
    badge.set_clip_rect(screen);
    badge.painter().rect(rect, 6.0, t.chrome, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
    icons::paint(&badge, Rect::from_min_size(rect.min + vec2(8.0, 6.0), vec2(16.0, 16.0)), "app-window", 15.0, t.accent);
    badge.painter().galley(rect.min + vec2(30.0, (rect.height() - label.size().y) / 2.0), label, t.text);
}

/// Where the tab at `from` lands when dropped with the pointer at `x`: past every other tab
/// whose centre is left of the pointer. `slots` are the tabs' indices and rects, in order.
fn drop_index(slots: &[(usize, Rect)], from: usize, x: f32) -> usize {
    slots.iter().filter(|(i, r)| *i != from && r.center().x < x).count()
}

/// The x of the line marking where the tab at `from` drops at `to`: in the gap before the other
/// tab it lands in front of, or after the last. `None` when it would stay where it is.
fn drop_marker(slots: &[(usize, Rect)], from: usize, to: usize, gap: f32) -> Option<f32> {
    if slots.iter().position(|(i, _)| *i == from) == Some(to) {
        return None;
    }
    let mut others = slots.iter().filter(|(i, _)| *i != from).map(|(_, r)| r);
    match to.checked_sub(1) {
        None => others.next().map(|r| r.left() - gap / 2.0),
        Some(before) => others.nth(before).map(|r| r.right() + gap / 2.0),
    }
}

/// The tabs' slots in reading order, in a space where reading runs left to right: when the tabs
/// read from the right (`mirrored`), their order is reversed and x flipped, so `drop_index` and
/// `drop_marker` serve both directions.
fn reading_order(slots: &[(usize, Rect)], mirrored: bool) -> Vec<(usize, Rect)> {
    if !mirrored {
        return slots.to_vec();
    }
    slots.iter().rev().map(|(i, r)| (*i, Rect::from_x_y_ranges(-r.right()..=-r.left(), r.y_range()))).collect()
}

/// Where a mirrored strip that has just started to scroll goes (`max_offset`, the far end of a
/// scroll area that runs left to right, is where its tabs start to read), and whether it has gone
/// there. Once only, so the user's own scrolling stands; a strip that stops scrolling starts again.
fn mirrored_start(mirrored: bool, max_offset: f32, started: bool) -> (Option<f32>, bool) {
    if !mirrored || max_offset.is_nan() || max_offset <= 0.5 {
        return (None, false);
    }
    if started { (None, true) } else { (Some(max_offset), true) }
}

/// How wide tabs of `natural` widths, each at most `cap`, are laid out `gap` apart.
fn tabs_shown_width(natural: &[f32], cap: Option<f32>, gap: f32) -> f32 {
    let tabs: f32 = natural.iter().map(|w| cap.map_or(*w, |cap| w.min(cap))).sum();
    tabs + gap * natural.len().saturating_sub(1) as f32
}

/// A scroll arrow beside the tabs; dimmed (and inert) at its end. True when clicked.
fn arrow(ui: &mut egui::Ui, icon: &str, enabled: bool, tip: &str) -> bool {
    ui.add_enabled_ui(enabled, |ui| icons::button(ui, icon, TAB_ARROW, false, tip)).inner.clicked()
}

/// A tab name, at most 28 characters (longer names end in "…").
fn tab_name(name: &str) -> String {
    if name.chars().count() > 28 { format!("{}…", name.chars().take(27).collect::<String>()) } else { name.to_string() }
}

/// The width a tab takes when nothing has to shrink.
fn tab_natural_width(ui: &egui::Ui, t: &Tokens, name: &str) -> f32 {
    let label = tab_name(name);
    ui.fonts_mut(|f| f.layout_no_wrap(label, theme::regular(13.0), t.text).size().x) + TAB_CHROME
}

/// The widest any tab may be so that tabs of `natural` widths, `gap` apart, fit in `budget`:
/// narrow tabs keep their width and the rest share what is left equally (as browsers do).
/// `None` when every tab fits as it is; never below `min` (then the strip scrolls).
fn tab_cap(natural: &[f32], budget: f32, gap: f32, min: f32) -> Option<f32> {
    let n = natural.len();
    if n == 0 {
        return None;
    }
    let mut left = budget - gap * (n - 1) as f32;
    if natural.iter().sum::<f32>() <= left {
        return None;
    }
    let mut sorted = natural.to_vec();
    sorted.sort_by(f32::total_cmp);
    for (k, w) in sorted.iter().enumerate() {
        let share = left / (n - k) as f32;
        if *w > share {
            return Some(share.max(min));
        }
        left -= w;
    }
    None
}

/// Draw one tab with its icon, elided label, close button and unsaved dot; records a close request and
/// returns the tab response for drag handling.
struct TabSpec<'a> {
    id: egui::Id,
    theme: &'a Tokens,
    icon: &'a str,
    name: &'a str,
    file: Option<&'a str>,
    dirty: bool,
    active: bool,
    index: usize,
    cap: Option<f32>,
    height: f32,
    draggable: bool,
}

fn tab(ui: &mut egui::Ui, spec: TabSpec<'_>, close: &mut Option<usize>) -> egui::Response {
    let TabSpec { id, theme: t, icon, name, file, dirty, active, index, cap, height, draggable } = spec;
    let font = theme::regular(13.0);
    let mut label = tab_name(name);
    // A shrunk tab shows as much of its name as fits (the tooltip has all of it).
    if let Some(cap) = cap {
        let room = (cap - TAB_CHROME).max(0.0);
        label = crate::panels::ellipsized_prefix(&label, |s| crate::bidi::layout_ltr(ui, s.to_owned(), font.clone(), t.text).size().x <= room);
    }
    // Logical text, laid out explicitly left to right: the fork shapes and reorders it once,
    // and an Arabic file name keeps its extension at the visual end. AccessKit names stay logical.
    let label_color = if active { t.text } else { t.text_muted };
    let label_galley = crate::bidi::layout_ltr(ui, label.clone(), font.clone(), label_color);
    let text_w = label_galley.size().x;
    let width = cap.map_or(text_w + TAB_CHROME, |cap| (text_w + TAB_CHROME).min(cap));
    // Full strip height so the active tab sits on the mode bar instead of floating in the title bar.
    let height = ui.available_height().max(height);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let a11y = if dirty { format!("{name} (edited)") } else { name.to_string() };
    let sense = if draggable { Sense::click_and_drag() } else { Sense::click() };
    let resp = craft_ui::tabs::Tab::new(id, &a11y, active).sense(sense).focus_stroke(Stroke::new(1.0, t.accent)).show_at(ui, rect, |ui, resp| {
        let press = theme::Press::track(ui, resp);
        let bg = if active {
            press.fill(t.chrome, t.chrome.lerp_to_gamma(t.hover, 0.65), t.hover)
        } else {
            press.fill(Color32::TRANSPARENT, t.hover, t.pressed)
        };
        if bg.a() > 0 {
            ui.painter().rect_filled(rect, CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 }, bg);
        }
        icons::paint(
            ui,
            Rect::from_min_size(rect.min + vec2(6.0, (height - 16.0) / 2.0), vec2(16.0, 16.0)),
            icon,
            15.0,
            if active { t.accent } else { t.text_muted },
        );
        ui.painter().galley(rect.min + vec2(28.0, (rect.height() - label_galley.size().y) / 2.0), label_galley.clone(), label_color);
    });
    let x_rect = Rect::from_center_size(rect.right_center() - vec2(16.0, 0.0), vec2(20.0, 20.0));
    let x = ui.interact(x_rect, id.with("close"), Sense::click());
    let x_press = theme::Press::track(ui, &x);
    x_press.wash(ui, x_rect, 4, false);
    // Unsaved changes: a dot where the close button sits, until the tab is hovered.
    if dirty && !resp.hovered() && !x.hovered() {
        ui.painter().circle_filled(x_rect.center(), 4.0, if active { t.text } else { t.text_muted });
    } else if active || resp.hovered() || x.hovered() {
        icons::paint(ui, x_rect.translate(x_press.offset()), "x", 13.0, t.text_muted);
    }
    if theme::hand(x).clicked() {
        *close = Some(index);
    }
    let shown = match file {
        Some(file) => format!("{name}\n{file}"),
        None => name.to_string(),
    };
    theme::hand(resp).on_hover_text(if dirty { crate::i18n::fmt(tl!("{name} — unsaved changes"), &[("name", &shown)]) } else { shown })
}

/// Width the print, save and info buttons and their gaps take in the mode bar: three buttons, the
/// 4 pt `item_spacing` after each of them (three gaps, not two), and the 8 pt spacer.
const MODE_BAR_RIGHT: f32 = 3.0 * 32.0 + 3.0 * 4.0 + 8.0;
/// Narrowest search field the mode bar shows; below it the field becomes an icon button.
const MODE_BAR_SEARCH_MIN: f32 = 140.0;

pub fn mode_bar(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    // The document in the active tab may hide the menu or the tools (`crate::viewer_prefs`).
=======
/// Compose the window: title bar, mode bar, view rail and the dock, whose document panel holds the
/// pages.
///
/// The shell carries out every screen-mode change; the mode it ends the pass with goes back to the
/// app, which does the presentation work in one place.
pub(crate) fn shell(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    // Production's dialogs end with their buttons: no close x in the title row.
    craft::ui::dialog::set_close_button(ui.ctx(), false);
>>>>>>> v0.23.2
    let hidden = app.hidden_interface();
    let modes_visible = !hidden.mode_bar(app.native_menu.is_some());
    let window_ui = !hidden.window_ui;
    let fallback_rail = window_ui && side_panels::rail_anchor(app).is_none();
    let out = AppShell::new(WindowKey::main())
        .toast_alignment(egui::Align2::CENTER_BOTTOM)
        .screen_mode(Bind::given(app.screen_mode))
        // A presentation shows the page and nothing else, so no reveal brings the bars back.
        .allow_reveal(false)
        // macOS with a right-to-left system language puts the traffic lights at the right: the title bar mirrors
        // with them, Home beside the lights and the tabs reading from the right (production 4448ee940).
        .title_follows_lights(true)
        .title_bar(|ui, _, app: &mut PdfCraftApp| title_bar(app, ui))
        .top(Slot::new("modes").visible(modes_visible), |ui, _, app: &mut PdfCraftApp| mode_bar::show(app, ui))
        .start(
            Slot::new("view-rail-start").visible(fallback_rail && app.rail_side == craft::behavior::DockSide::Start),
            |ui, _, app: &mut PdfCraftApp| view_rail::show(app, ui),
        )
        .end(Slot::new("view-rail").visible(fallback_rail && app.rail_side == craft::behavior::DockSide::End), |ui, _, app: &mut PdfCraftApp| {
            view_rail::show(app, ui)
        })
        .body(|ui, _, app: &mut PdfCraftApp| window_body(app, ui))
        .show(ui, app);
    // PLAN: assumed `set_screen_mode(&mut self, ScreenMode)` (pdf-shell-w8)
    app.set_screen_mode(out.screen_mode);
}

/// The dock, under the veil that shows files held over the window. Files dropped on the window open as
/// documents; the Combine files tab takes its own through its veil.
fn window_body(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let mut dropped = None;
    let organize = app.active_ids().is_some_and(|(index, id)| {
        app.session.get(id).is_some_and(|doc| doc.allows_assembly()) && app.views.get(index).is_some_and(|view| view.organize)
    });
    let veil = DropVeil::new(tl!("Drop to open the files"));
    let veil = if organize { veil.positional() } else { veil };
    let _ = veil.show_with_files(ui, |ui, files| {
        if let Some(files) = files {
            dropped = Some(files.files.clone());
        }
        side_panels::dock(app, ui);
    });
    if let Some(files) = dropped
        && !app.combine_showing()
    {
        // While the page grid shows, it takes files dropped anywhere in the window: one let go off the grid goes
        // in after the last page, as there is no gap under the pointer to say where.
        let grid = app.active_ids().filter(|(_, id)| app.session.get(*id).is_some_and(|doc| doc.allows_assembly())).map(|(index, _)| index);
        match grid.and_then(|index| app.views.get_mut(index)).filter(|view| view.organize) {
            Some(view) => view.dropped_files = Some((usize::MAX, files)),
            None => {
                let ctx = ui.ctx().clone();
                app.open_dropped(&ctx, files);
            }
        }
    }
}

/// The title bar: Home, the document tabs and Open, then the community, shortcuts, theme and
/// Preferences buttons. The window's caption buttons are the bar's own.
fn title_bar(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let (theme_icon, theme_label) = match app.theme_preference {
        ModeChoice::System => ("monitor", tl!("Use system setting")),
        ModeChoice::Light => ("sun", tl!("Light gray")),
        ModeChoice::Dark => ("moon", tl!("Dark gray")),
    };
<<<<<<< HEAD
    let has = |has: bool, label: &'static str| has.then_some(label);
    let mut items = vec![
        item(RightPanel::Comments, "message-square-text", "Comments", has(has_comments, "Has comments")),
        item(RightPanel::Bookmarks, "bookmark", "Bookmarks", has(has_outline, "Has bookmarks")),
        item(RightPanel::Pages, "files", "Page thumbnails", None),
        item(RightPanel::Fields, "text-cursor-input", "Form fields", has(has_fields, "Has form fields")),
        item(RightPanel::Layers, "layers", "Layers", has(has_layers, "Has layers")),
        item(RightPanel::Attachments, "paperclip", "Attachments", has(has_files, "Has attachments")),
        item(RightPanel::Signatures, "signature", "Signatures", has(has_signatures, "Signed")),
    ];
    if has_check {
        items.push(item(RightPanel::Accessibility, "accessibility", "Accessibility Checker", None));
    }
    items.push(item(RightPanel::Tags, "tag", "Tags", None));
    // Atlas fork: the takeoff marks.
    items.push(item(RightPanel::Takeoff, "list-checks", "Takeoff", None));
    let view = &mut app.views[index];
    let mut page_display = None;
    let rail = Rail::new(egui::Id::unique("rail"))
        .edge(app.side_panels.rail_edge())
        .width(49.0)
        .frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::symmetric(1, 8)).stroke(Stroke::new(1.0, t.divider)))
        .show(ui, &items, app.right.as_ref(), |ui| {
            // Page navigation cluster at the bottom, a panel of its own so that in a short
            // window the buttons above scroll instead of running into it (#3282).
            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let right = app.side_panels.rail_on_right();
                let dock_tip = if right { tl!("Dock navigation rail on Left") } else { tl!("Dock navigation rail on Right") };
                if icons::button(ui, if right { "panel-left" } else { "panel-right" }, 32.0, false, dock_tip).clicked() {
                    app.side_panels.rail_side = if right { crate::side_panels::ToolsSide::Left } else { crate::side_panels::ToolsSide::Right };
                }
                // Between rotate and zoom, as in Acrobat. Its command runs once `view` is free.
                let tip = crate::i18n::fmt(tl!("Page display: {layout}"), &[("layout", tl!(view.layout.label()))]);
                let resp = icons::button(ui, view.layout.icon(), 32.0, false, &tip);
                page_display = egui::Popup::menu(&resp)
                    .show(|ui| {
                        ui.set_min_width(220.0);
                        rail_view_menu(ui, view)
                    })
                    .and_then(|r| r.inner);
                let tip = crate::commands::key_tip(ui.ctx(), tl!("Rotate view clockwise ({key})"), crate::commands::ROTATE_CW);
                if icons::button(ui, "rotate-cw", 32.0, false, &tip).clicked() {
                    view.rotate_view(true);
                }
                // Not `columns-2` while fitting the page: that is the two-page view's icon.
                let fit_icon = if view.fit == Fit::Width { "maximize" } else { "maximize-2" };
                if icons::button(ui, fit_icon, 32.0, false, tl!("Toggle fit page / fit width")).clicked() {
                    view.fit = if view.fit == Fit::Width { Fit::Page } else { Fit::Width };
                    view.goto = Some((view.current, 0.0));
                }
                // Out and in side by side right under the zoom field, so they are found with it.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    // Two buttons across the rail, each leaving a pixel to the rail's edge.
                    let side = (ui.available_width() / 2.0).floor();
                    let tip = crate::commands::key_tip(ui.ctx(), tl!("Zoom out ({key})"), crate::commands::ZOOM_OUT);
                    if icons::button(ui, "zoom-out", side, false, &tip).clicked() {
                        view.zoom_step(false);
                    }
                    let tip = crate::commands::key_tip(ui.ctx(), tl!("Zoom in ({key})"), crate::commands::ZOOM_IN);
                    if icons::button(ui, "zoom-in", side, false, &tip).clicked() {
                        view.zoom_step(true);
                    }
                });
                let id = egui::Id::unique("zoom-input");
                let draft = id.with("draft");
                let mut typed = ui.data(|d| d.get_temp::<String>(draft)).unwrap_or_else(|| format!("{:.0}%", view.zoom * 100.0));
                let edit = egui::TextEdit::singleline(&mut typed)
                    .id(id)
                    .align(egui::Align2::CENTER_CENTER)
                    .font(theme::medium(12.0))
                    .text_color(t.text)
                    .frame(egui::Frame::NONE)
                    .margin(RAIL_FIELD_MARGIN);
                let r = rail_field(ui, &t, edit).on_hover_text(tl!("Zoom — type a percentage and press Enter"));
                ui.ctx().accesskit_node_builder(id, |node| node.set_label(tl!("Zoom")));
                if r.gained_focus() {
                    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(typed.chars().count()));
                    state.cursor.set_char_range(Some(all));
                    state.store(ui.ctx(), id);
                }
                if r.has_focus() {
                    ui.data_mut(|d| d.insert_temp(draft, typed.clone()));
                } else {
                    ui.data_mut(|d| d.remove::<String>(draft));
                    if r.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        && let Some(zoom) = DocView::parse_zoom_percent(&typed)
                    {
                        view.set_zoom(zoom);
                    }
                }
                ui.add_space(6.0);
                if icons::button(ui, "chevron-down", 30.0, false, tl!("Next page")).clicked() {
                    view.step_page(true);
                }
                if icons::button(ui, "chevron-up", 30.0, false, tl!("Previous page")).clicked() {
                    view.step_page(false);
                }
                // History is distinct from stepping to the adjacent page, and belongs to this tab.
                for (forward, icon, label, shortcut, enabled) in [
                    (true, "chevron-right", tl!("Next view"), crate::commands::NEXT_VIEW, !view.forward.is_empty()),
                    (false, "chevron-left", tl!("Previous view"), crate::commands::PREV_VIEW, !view.back.is_empty()),
                ] {
                    let tip = format!("{label} ({})", crate::commands::shortcut_label(ui.ctx(), shortcut));
                    if ui.add_enabled_ui(enabled, |ui| icons::button(ui, icon, 30.0, false, &tip)).inner.clicked() {
                        view.view_history(forward);
                    }
                }
                let font = theme::regular(11.0);
                let mut position = page_position(view.current, page_count, labels.get(view.current).map_or("", String::as_str));
                if widgets::text_width(ui, &position, &font) > ui.available_width() {
                    position = page_count.to_string();
                }
                // Out of range (an empty document), like `page_position`: "Page 0 of 0", never past the end.
                let shown = if view.current < page_count { view.current + 1 } else { page_count };
                let of = crate::i18n::fmt(tl!("Page {p} of {n}"), &[("p", &shown.to_string()), ("n", &page_count.to_string())]);
                ui.label(egui::RichText::new(position).font(font).color(t.text_muted)).on_hover_text(of);
                let page_input_id = view.page_input_id();
                // Consume replacement selection once, including when the editor has lost focus.
                let reselect = std::mem::take(&mut view.page_input_reselect);
                // Navigation updates the idle display, never the text being edited.
                if !ui.memory(|m| m.has_focus(page_input_id)) {
                    view.page_input = view.current_page_label(labels.get(view.current).map(String::as_str));
                } else if reselect {
                    // The replacement changed the label while egui retained this editor's cursor.
                    let mut state = egui::TextEdit::load_state(ui.ctx(), page_input_id).unwrap_or_default();
                    let end = egui::text::CCursor::new(view.page_input.chars().count());
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
                    state.store(ui.ctx(), page_input_id);
                }
                let edit = egui::TextEdit::singleline(&mut view.page_input)
                    .id(page_input_id)
                    .align(egui::Align2::CENTER_CENTER)
                    .font(theme::medium(12.0))
                    .frame(egui::Frame::NONE)
                    .margin(RAIL_FIELD_MARGIN);
                let r = rail_field(ui, &t, edit)
                    .on_hover_text(tl!("Current page — type a page number or label (such as iv) and press Enter"))
                    .accessible_name(tl!("Current page"));
                if r.lost_focus() {
                    if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        // A page label first (logical page numbers, as Acrobat), then a number.
                        let typed = view.page_input.clone();
                        view.go_to_typed(&typed, &labels);
                    }
                    view.page_input = view.current_page_label(labels.get(view.current).map(String::as_str));
                }
=======
    // The button names the choice it shows; a click steps to the next one.
    let theme_label = format!("{}: {theme_label}", tl!("Display theme"));
    let out = TitleBar::new()
        .trailing(|ui, _| {
            Button::command("help.discord").label("Discord").icon(IconId::new("messages-square")).tooltip(tl!("Join the ArtCraft Discord")).show(ui);
            IconButton::command(IconId::new("circle-help"), "help.shortcuts").show(ui);
            let theme_button = IconButton::command(IconId::new(theme_icon), ThemeChoice::NextMode.command()).label(theme_label.clone()).show(ui);
            let opener = theme_button.response().clone();
            Menu::context(tl!("Appearance"), &opener).show(ui, |ui, _| {
                let appearance = CommandRef::with_params("app.preferences", serde_json::json!({ "tab": "appearance" }));
                MenuItem::command(appearance).label(tl!("Appearance settings…")).show(ui);
>>>>>>> v0.23.2
            });
            IconButton::command(IconId::new("settings"), "app.preferences").show(ui);
        })
        .show(ui, |ui, _| {
            let home = app.active.is_none() && !app.combine_showing();
            if IconButton::new(IconId::new(HOME_ICON)).label(tl!("Home")).selected(home).show(ui).clicked() {
                app.active = None;
                app.combine_tab.focused = false;
            }
            doc_tabs::strip(app, ui, Place::Main);
        })
        .output;
    if out.close_requested {
        app.request_quit(&ctx);
    }
}

/// What the rail shows under the page box: the page count, or, when the current page's label is
/// not its physical number (front matter numbered i, ii, …), its position as "3/180" (#2834).
fn page_position(current: usize, count: usize, label: &str) -> String {
    let number = current.saturating_add(1).to_string();
    if label.is_empty() || label == number || current >= count { count.to_string() } else { format!("{number}/{count}") }
}

#[cfg(test)]
mod page_position_tests {
    use super::page_position;

    #[test]
    fn position_shows_only_when_the_label_is_not_the_page_number() {
        assert_eq!(page_position(0, 180, "i"), "1/180");
        assert_eq!(page_position(2, 180, "1"), "3/180");
        assert_eq!(page_position(2, 180, "3"), "180");
        assert_eq!(page_position(2, 180, ""), "180");
        assert_eq!(page_position(0, 0, "i"), "0");
        assert_eq!(page_position(usize::MAX, 3, "x"), "3");
    }
}
