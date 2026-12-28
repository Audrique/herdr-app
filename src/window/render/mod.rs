pub(in crate::window) mod corners;
pub(in crate::window) mod overlays;
pub(in crate::window) mod pane_size;
mod panes;
pub(in crate::window) mod titlebar;
pub(in crate::window) mod tree;

use crate::layout::{Axis, Node, Size as Span};
use crate::window::input::{overlay_terminal_block, terminal_block};
use crate::window::{AppWindow, LayoutPass, SheetFit, key_context};
use crate::workspace::settings;
use gpui::*;
use herdr_shell::action::ShellAction;

/// The shipped sheet can shrink its side columns down to their minimums.
/// If even those won't fit, put the utility below the tab instead of
/// clipping either the terminal or the utility's input off the right edge.
pub(in crate::window) fn sheet_fit(root: &Node, width: f32) -> Option<SheetFit> {
    let sidebar = root.find("sidebar")?;
    let body = root.find("work-body")?;
    let sheet = body.find("sheet")?;
    let [main, panel] = sheet.children() else {
        return None;
    };
    if main.hidden || main.id != "main" || panel.id != "panel" || sheet.axis() != Some(Axis::Row) {
        return None;
    }
    let fixed = |row: &Node| {
        row.children()
            .iter()
            .filter(|n| !n.hidden)
            .map(|n| match n.size {
                Some(Span::Px { px }) => px
                    .max(n.min.unwrap_or_default())
                    .min(n.max.unwrap_or(f32::INFINITY)),
                _ => 0.0,
            })
            .sum::<f32>()
    };
    let preferred = main.min? + fixed(body);
    let rail = if sidebar.hidden {
        0.0
    } else {
        sidebar.min.unwrap_or_default()
    };
    let divider = pane_size::separator_width(sheet, pane_size::gap(sheet, None));
    Some(SheetFit {
        stacked: !panel.hidden && width - fixed(root) < preferred + panel.min? + divider,
        // At high zoom even the rail and the preferred tab width may not fit.
        min_work: preferred.min((width - rail).max(0.0)),
    })
}

impl Render for AppWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::bench::count(&crate::bench::WINDOW);
        let _timed = crate::bench::timed(&crate::bench::WINDOW_US);
        crate::bench::frame_start();
        crate::terminal::next_frame();
        window.set_rem_size(px(settings::ui_font_size()));
        // A terminal the person clicked into becomes the focused pane.
        let clicked = self
            .terms
            .iter()
            .find(|(_, t)| t.focus.is_focused(window))
            .map(|(id, _)| id.clone());
        if clicked.is_some() && self.focused_block.take().is_some() {
            self.publish_snapshot(cx);
        }
        // A window's terminal with the keyboard is what focused() reports; the pane under it stays.
        let in_window =
            overlay_terminal_block(&self.overlays, clicked.as_deref()).map(|n| n.id.clone());
        if in_window != self.window_terminal {
            self.window_terminal = in_window;
            self.publish_snapshot(cx);
        }
        if let Some(id) = clicked
            && self.focused_pane.as_deref() != Some(id.as_str())
            && (self.model.tab_of(&id).is_some()
                || terminal_block(self.shown_chrome(), Some(&id)).is_some())
        {
            self.model.focus_pane(&id);
            self.focused_pane = Some(id);
            self.synced_model_pane = self.model.focused_pane();
            self.publish_snapshot(cx);
        }
        self.publish_focused_selection(window, cx);
        self.tick_floats(window);
        self.apply_titlebar(window);
        self.apply_blur(window);
        self.check_fullscreen(window, cx);
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        self.sync_browser();
        if self.host.snapshots.publish_window(self.window_json(window)) {
            self.refresh_snapshot_mods(cx);
        }
        // On these platforms GPUI keeps the last in-window position after pointer exit.
        // On macOS is_window_hovered reports keyboard focus.
        self.dividers.window_hovered = !cfg!(any(
            target_os = "linux",
            target_os = "windows",
            target_os = "freebsd"
        )) || window.is_window_hovered();
        // Mods can reorder agents without a window command.
        if self.shows_agent() {
            self.sync_terminal_padding(cx);
        }
        let focused = self.focused_path(window, cx);
        let viewport = window.viewport_size();
        let mut pass = LayoutPass::default();
        if self.layout_name == "main" {
            pass.sheet = sheet_fit(
                self.shown_chrome(),
                f32::from(viewport.width) / settings::zoom(),
            );
        }
        let background = settings::color_or_literal("background");
        let scope = corners::Scope::root(self.chrome.window_blur, background);
        // Leave the sheet mounted and its split measurements intact. Only
        // the selected block paints, without pane headers or window grips.
        let tree = if let Some(node) = self.fullscreen_node()
            && let Some(content) = node.content()
        {
            self.render_block(node, content, &focused, scope, &mut pass, cx)
        } else {
            let tree = self.render_node(self.shown_chrome(), &focused, None, scope, &mut pass, cx);
            self.window_frame(tree, window, cx)
        };
        let overlays = self.render_overlays(viewport, &mut pass, cx);
        // GPUI drops a removed handle without sending its hover-leave callback.
        self.dividers
            .hovered
            .retain(|key| pass.dividers.contains(key));
        let tracker = self.float_tracker(cx);
        let win_tracker = self.window_tracker(cx);
        let pane_drag = self.pane_drag_layer(cx);
        let mut keys = key_context("Herdr", "layout", &self.layout_name);
        // Keep the managed mod's key section active without focusing its anchor.
        if self.host.keyboard.navigating() && !self.whistle_input_yielded(window, cx) {
            keys.set("mod", "nix-whistle");
        }
        div()
            .id("herdr")
            .track_focus(&self.focus)
            .key_context(keys)
            .size_full()
            .relative()
            .bg(background)
            .text_color(settings::color_or_literal("foreground"))
            .font_family(settings::get().ui_font_family.clone())
            .on_action(cx.listener(|this, a: &ShellAction, w, cx| {
                #[cfg(any(target_os = "macos", test))]
                if matches!(a.id(), "terminal.copy" | "terminal.paste")
                    && crate::platform::macos::dispatch_edit(
                        a,
                        this.terms
                            .values()
                            .any(|t| t.view.read(cx).owns_keyboard_focus(w, cx)),
                        w,
                        cx,
                    )
                {
                    return;
                }
                // Nothing selected: the copy chord goes to the program (#216).
                if a.id() == "terminal.copy" {
                    if !this.copy_key(w, cx) {
                        cx.propagate();
                    }
                    return;
                }
                this.run_action(a.id(), w, cx);
            }))
            .on_action(cx.listener(
                |this, a: &crate::keys::CommandBinding, w, cx| match a.command() {
                    Ok((name, args)) => {
                        #[cfg(target_os = "macos")]
                        if let Some(action) = crate::platform::macos::action(&name) {
                            w.dispatch_action(action, cx);
                            return;
                        }
                        this.run_key(&name, args, w, cx);
                    }
                    Err(error) => this.command_error("Key binding", &error, w, cx),
                },
            ))
            // Ctrl (Cmd) alone shows links in the pane under the pointer, focused or not.
            .on_modifiers_changed(cx.listener(|this, _: &ModifiersChangedEvent, _, cx| {
                for t in this.terms.values() {
                    if t.view.read(cx).hovered() {
                        t.view.update(cx, |_, cx| cx.notify());
                    }
                }
            }))
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if (this.pane_drag.is_some() || cx.has_active_drag())
                    && crate::keys::dialog::action(cx, &ev.keystroke) == Some("cancel")
                {
                    if this.pane_drag.is_some() {
                        this.cancel_pane_drag(cx);
                        cx.stop_propagation();
                        return;
                    } else if cx.stop_active_drag(window) {
                        cx.stop_propagation();
                        return;
                    }
                }
                // Preserve native shortcuts, but route raw Normal keys independently
                // of the current native focus. Terminal admissions also guard IME/replay.
                if this.host.keyboard.navigating() && !this.whistle_input_yielded(window, cx) {
                    if let Some((id, view)) = this.whistle_view(cx) {
                        this.whistle_input(id, window, cx, |window, cx| {
                            herdr_shell::ScriptView::dispatch_root_key_down(&view, ev, window, cx);
                        });
                    }
                    cx.stop_propagation();
                }
            }))
            .capture_any_mouse_down(cx.listener(|this, ev: &MouseDownEvent, _, _| {
                this.pointer = ev.position;
                #[cfg(any(target_os = "linux", windows))]
                if let Some(browser) = this.browser.active() {
                    browser.return_keyboard();
                }
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                this.drag_window(ev, window);
                if this.dividers.drag.is_none() {
                    return;
                }
                if ev.pressed_button != Some(MouseButton::Left) {
                    this.finish_divider_drag(window, cx);
                    return;
                }
                this.drag_to(ev.position);
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.drag_from = None;
                    this.finish_divider_drag(window, cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.finish_divider_drag(window, cx);
                }),
            )
            .child(tree)
            .children(overlays)
            .children(tracker)
            .children(win_tracker)
            .child(pane_drag)
            .child(crate::bench::frame_end())
    }
}
