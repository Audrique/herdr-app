pub(in crate::terminal) mod bidi;
pub(in crate::terminal) mod fonts;
pub(in crate::terminal) mod glyphs;
pub(in crate::terminal) mod padding;
pub(in crate::terminal) mod paint;
pub(in crate::terminal) mod rows;
pub(in crate::terminal) mod sprites;

use crate::terminal::grid::{grid_size, pad};
use crate::terminal::input::pointer::link_mods;
use crate::terminal::input::scroll::{scrollbar_grab_at, scrollbar_row_at};
use crate::terminal::render::fonts::cell_size;
use crate::terminal::render::paint::{paint_grid, paint_size_hatch};
use crate::terminal::vt::Select;
use crate::terminal::{TerminalEvent, TerminalView, hsla, vt};
use ghostty_sys::*;
use gpui::prelude::FluentBuilder as _;
use gpui::*;

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.publish_scroll_if_changed(cx);
        crate::bench::count(&crate::bench::TERMINAL);
        let terminal_focused = self.focus.is_focused(window);
        if terminal_focused {
            self.find.terminal_focused();
        }
        let search_focused = self.find_field_focused(window, cx);
        let managed_find = search_focused && crate::mods::whistle_owner().is_some();
        // The find input is part of this terminal's interaction, not a loss of
        // attention to the terminal itself. Keep core focus/cursor state, while
        // only installing the terminal's IME handler when its own focus handle
        // owns keyboard input.
        let focused = terminal_focused || search_focused;
        let focus_seen = std::mem::replace(&mut self.focus_seen, true);
        if focused != self.was_focused {
            self.was_focused = focused;
            let g = self.grid.borrow();
            // Restoring the window's focus handle is passive.
            if focus_seen || !g.size_control {
                if let Some(ch) = g.channel {
                    g.core.focus(ch, focused);
                } else {
                    self.pending_focus = focused;
                }
            }
        }
        let show_fit = self.grid.borrow().show_fit();
        let cell = cell_size(window);
        let hover = self.grid.borrow().hover;
        let found = match hover.filter(|_| link_mods(&window.modifiers())) {
            Some(pos) => self.link_at(pos, cx),
            None => {
                self.clear_link_query();
                None
            }
        };
        let (link, spans) = found.unzip();
        self.link = link;
        self.grid.borrow_mut().link_spans = spans.unwrap_or_default();
        let grid = self.grid.clone();
        let grid_paint = self.grid.clone();
        let fit_view = cx.entity().downgrade();
        let selection_view = fit_view.clone();
        let (input_focus, input_view) = (self.focus.clone(), cx.entity());
        let ended = self
            .ended
            .clone()
            .or_else(|| self.lost.then(|| "reconnecting to core…".to_owned()));
        let search_input = self.find.visible_input();

        div()
            .id(SharedString::from(format!("term-{}", self.address)))
            .track_focus(&self.focus)
            .key_context("Terminal")
            .size_full()
            .relative()
            // Below 1, the layout's background shows through (cells a program colors stay solid).
            .bg(hsla(vt::theme().bg).opacity(crate::workspace::settings::get().terminal_opacity))
            .on_action(
                cx.listener(|this, a: &herdr_shell::action::ShellAction, window, cx| {
                    if this.find_field_focused(window, cx) {
                        if matches!(
                            a.id(),
                            "nix-whistle.mode:whistle" | "nix-whistle.switch-mode"
                        ) && crate::mods::whistle_owner().is_some()
                        {
                            this.find.focus_controls(window, cx);
                            cx.notify();
                            return;
                        }
                        let action: Option<Box<dyn gpui::Action>> = match a.id() {
                            "terminal.copy" => Some(Box::new(gpui_base::input::Copy)),
                            "terminal.paste" | "terminal.paste_image"
                                if this.find.controls_focused(window) =>
                            {
                                cx.stop_propagation();
                                return;
                            }
                            "terminal.paste" | "terminal.paste_image" => {
                                Some(Box::new(gpui_base::input::Paste))
                            }
                            _ => None,
                        };
                        if let Some(action) = action {
                            window.dispatch_action(action, cx);
                            cx.stop_propagation();
                            return;
                        }
                    }
                    // `send:<text>` bindings from keys.json type into this terminal.
                    match a.id().strip_prefix("send:") {
                        Some(_)
                            if this.find_field_focused(window, cx)
                                || crate::mods::whistle_normal() =>
                        {
                            cx.stop_propagation()
                        }
                        Some(text) => this.send(text.as_bytes()),
                        None => cx.propagate(),
                    }
                }),
            )
            .on_key_down(cx.listener(Self::key_down))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.dropped(paths.paths().to_vec(), cx)
            }))
            .on_drop(cx.listener(Self::dropped_from_mod))
            .on_scroll(cx.listener(Self::scroll))
            .when(self.link.is_some(), |d| d.cursor_pointer())
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !hovered {
                    this.grid.borrow_mut().hover = None;
                    this.clear_link_query();
                    if this.link.is_some() {
                        cx.notify();
                    }
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    this.focus.focus(window, cx);
                    if crate::mods::whistle_normal() {
                        cx.emit(TerminalEvent::Clicked);
                    }
                    this.grid.borrow().request_fit();
                    cx.notify();
                    if link_mods(&ev.modifiers) && this.click_link(ev.position, cx) {
                        return;
                    }
                    let mut g = this.grid.borrow_mut();
                    if let (Some(track), Some(thumb)) = (g.track, g.thumb)
                        && track.contains(&ev.position)
                    {
                        let grab = scrollbar_grab_at(
                            f32::from(thumb.origin.y),
                            f32::from(thumb.size.height),
                            f32::from(ev.position.y),
                        );
                        this.scrollbar_grab = Some(grab);
                        if !thumb.contains(&ev.position) {
                            let sb = g.vt.scrollbar();
                            let top = f32::from(ev.position.y - track.origin.y) - grab;
                            let min = f32::from(g.cell.height);
                            g.vt.scroll_to_row(scrollbar_row_at(
                                sb.total,
                                sb.len,
                                f32::from(track.size.height),
                                min,
                                top,
                            ));
                        }
                        drop(g);
                        this.publish_scroll_if_changed(cx);
                        cx.notify();
                        cx.stop_propagation();
                        return;
                    }
                    drop(g);
                    if this.mouse(
                        GHOSTTY_MOUSE_ACTION_PRESS,
                        Some(ev.button),
                        ev.position,
                        ev.modifiers,
                    ) {
                        // The program took the click: Herdr's old selection ends, so a copy can't repeat it.
                        this.clear_selection(cx);
                    } else {
                        this.start_selection(
                            ev.position,
                            ev.modifiers.shift && ev.click_count <= 1,
                            cx,
                        );
                    }
                }),
            )
            // Right-click is Herdr's menu, even when the program tracks the mouse
            // (agent TUIs do, and then a pane had no menu at all), unless the pane
            // sends right-clicks to its program.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if this.right_click_to_program && this.takes_mouse(ev.modifiers) {
                        this.mouse(
                            GHOSTTY_MOUSE_ACTION_PRESS,
                            Some(ev.button),
                            ev.position,
                            ev.modifiers,
                        );
                    } else {
                        cx.emit(TerminalEvent::ContextMenu(ev.position));
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, ev: &MouseDownEvent, _, _cx| {
                    if !this.mouse(
                        GHOSTTY_MOUSE_ACTION_PRESS,
                        Some(ev.button),
                        ev.position,
                        ev.modifiers,
                    ) {
                        // macOS has no PRIMARY selection, so an unclaimed middle-click does nothing.
                        #[cfg(target_os = "linux")]
                        if let Some(text) = _cx
                            .read_from_primary()
                            .and_then(|item| item.text())
                            .filter(|text| !text.is_empty())
                        {
                            let bytes = this.grid.borrow().vt.paste_bytes(&text);
                            this.send(&bytes);
                        }
                        #[cfg(target_os = "windows")]
                        this.paste(_cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                this.grid.borrow_mut().hover = Some(ev.position);
                if link_mods(&ev.modifiers) || this.link.is_some() {
                    cx.notify();
                }
                if !this.selecting && ev.pressed_button.is_none() {
                    this.mouse(GHOSTTY_MOUSE_ACTION_MOTION, None, ev.position, ev.modifiers);
                }
            }))
            .child(
                canvas(
                    move |bounds, window, _cx| {
                        let (cols, rows) = grid_size(bounds.size, cell);
                        let mut grid = grid.borrow_mut();
                        grid.viewport = Some(bounds);
                        grid.fit(cols, rows, cell, window.scale_factor());
                        let foreign = grid.show_fit();
                        if show_fit != foreign {
                            let view = fit_view.clone();
                            window.on_next_frame(move |_, cx| {
                                let _ = view.update(cx, |_, cx| cx.notify());
                            });
                        }
                        let mut content = bounds;
                        if foreign {
                            let (pad_x, pad_y) = pad();
                            if grid.vt.cols < cols {
                                content.size.width = (cell.width * f32::from(grid.vt.cols)
                                    + px(2.0 * pad_x))
                                .min(bounds.size.width);
                            }
                            if grid.vt.rows < rows {
                                content.size.height = (cell.height * f32::from(grid.vt.rows)
                                    + px(2.0 * pad_y))
                                .min(bounds.size.height);
                            }
                        }
                        (grid.frame_for_padding(), content, foreign)
                    },
                    move |bounds, (frame, content, foreign), window, cx| {
                        window.with_content_mask(Some(ContentMask { bounds: content }), |window| {
                            paint_grid(content, &grid_paint, focused, frame, window, cx);
                        });
                        if foreign {
                            paint_size_hatch(bounds, content, window);
                        }
                        let view = selection_view.clone();
                        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = view.update(cx, |this, cx| {
                                    if this.scrollbar_grab.is_some() {
                                        if ev.pressed_button != Some(MouseButton::Left) {
                                            this.scrollbar_grab = None;
                                            return;
                                        }
                                        let mut g = this.grid.borrow_mut();
                                        let sb = g.vt.scrollbar();
                                        let (track, min) = (
                                            f32::from(g.cell.height) * f32::from(g.vt.rows),
                                            f32::from(g.cell.height),
                                        );
                                        let top = f32::from(ev.position.y - g.origin.y)
                                            - this.scrollbar_grab.unwrap_or(0.0);
                                        g.vt.scroll_to_row(scrollbar_row_at(
                                            sb.total, sb.len, track, min, top,
                                        ));
                                        drop(g);
                                        this.publish_scroll_if_changed(cx);
                                        cx.notify();
                                        return;
                                    }
                                    if !this.selecting
                                        && ev.pressed_button.is_some()
                                        && !this.grid.borrow().buttons_down.is_empty()
                                    {
                                        this.mouse(
                                            GHOSTTY_MOUSE_ACTION_MOTION,
                                            ev.pressed_button,
                                            ev.position,
                                            ev.modifiers,
                                        );
                                    }
                                    if this.selecting {
                                        this.selection_pointer = ev.position;
                                        if ev.pressed_button == Some(MouseButton::Left) {
                                            this.select(Select::Drag, ev.position, cx);
                                        } else {
                                            this.selection_scroll = None;
                                            this.finish_selection(Some(ev.position), cx);
                                        }
                                    }
                                });
                            }
                        });
                        window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = selection_view.update(cx, |this, cx| {
                                    if this.scrollbar_grab.is_some() {
                                        if ev.button == MouseButton::Left {
                                            this.scrollbar_grab = None;
                                            cx.stop_propagation();
                                        }
                                        return;
                                    }
                                    if (!this.selecting || ev.button != MouseButton::Left)
                                        && this.grid.borrow().buttons_down.contains(&ev.button)
                                    {
                                        this.mouse(
                                            GHOSTTY_MOUSE_ACTION_RELEASE,
                                            Some(ev.button),
                                            ev.position,
                                            ev.modifiers,
                                        );
                                    }
                                    if this.selecting && ev.button == MouseButton::Left {
                                        this.selection_scroll = None;
                                        this.finish_selection(Some(ev.position), cx);
                                        cx.stop_propagation();
                                    }
                                });
                            }
                        });
                        // While focused, the OS input methods (Pinyin, Japanese,
                        // dead keys) type into this terminal.
                        if terminal_focused {
                            window.handle_input(
                                &input_focus,
                                ElementInputHandler::new(bounds, input_view),
                                cx,
                            );
                        }
                    },
                )
                .size_full(),
            )
            .when(show_fit, |d| {
                use crate::workspace::settings::color;
                d.child(
                    div()
                        .absolute()
                        .top(if managed_find {
                            px(52.0) + crate::workspace::settings::z(22.)
                        } else if search_input.is_some() {
                            px(52.0)
                        } else {
                            px(8.0)
                        })
                        .left_2()
                        .right_2()
                        .flex()
                        .justify_end()
                        .child(
                            div()
                                .flex()
                                .min_w_0()
                                .items_center()
                                .gap_2()
                                .rounded_full()
                                .py_1()
                                .pl_2()
                                .pr_1()
                                .border_1()
                                .border_color(color("border"))
                                .bg(color("popover"))
                                .shadow_md()
                                .text_xs()
                                .text_color(color("foreground"))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child(
                                    div()
                                        .flex_none()
                                        .size(px(6.0))
                                        .rounded_full()
                                        .bg(color("accent")),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .child("Terminal size differs from this pane"),
                                )
                                .child(
                                    div()
                                        .id("fit-terminal")
                                        .flex_none()
                                        .rounded_full()
                                        .px_2()
                                        .bg(color("raised"))
                                        .hover(|d| d.bg(color("hover")))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.focus.focus(window, cx);
                                            this.grid.borrow().request_fit();
                                        }))
                                        .child("Click to fit"),
                                ),
                        ),
                )
            })
            .when_some(search_input, |d, input| {
                d.child(self.render_find(input, managed_find, window, cx))
            })
            .when_some(ended, |d, why| {
                d.child(
                    div()
                        .absolute()
                        .bottom_2()
                        .right_3()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(crate::workspace::settings::color("raised"))
                        .text_color(hsla(vt::theme().fg))
                        .text_xs()
                        .child(format!("[{why}]")),
                )
            })
            .when_some(self.sending.last(), |d, (_, label)| {
                d.child(
                    div()
                        .absolute()
                        .bottom_2()
                        .left_3()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(crate::workspace::settings::color("raised"))
                        .text_color(hsla(vt::theme().fg))
                        .text_xs()
                        .child(*label),
                )
            })
    }
}
