pub(in crate::terminal) mod bidi;
pub(in crate::terminal) mod fonts;
pub(in crate::terminal) mod glyphs;
pub(in crate::terminal) mod padding;
pub(in crate::terminal) mod paint;
pub(in crate::terminal) mod rows;
pub(in crate::terminal) mod sprites;

use crate::terminal::grid::{grid_size, pad};
use crate::terminal::render::fonts::cell_size;
use crate::terminal::render::paint::{paint_grid, paint_size_hatch};
use crate::terminal::{TerminalView, hsla, vt};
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

        // The find editor keeps Core focus, but has its own IME handler.
        let focused = terminal_focused || search_focused;
        self.report_focus(focused);
        let show_fit = self.grid.borrow().show_fit();
        let link = self.update_link_hover(window, cx);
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
            .on_action(cx.listener(Self::handle_action))
            .on_key_down(cx.listener(Self::key_down))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.dropped(paths.paths().to_vec(), cx)
            }))
            .on_drop(cx.listener(Self::dropped_from_mod))
            .on_scroll(cx.listener(Self::scroll))
            .when(link, |d| d.cursor_pointer())
            .on_hover(cx.listener(Self::hover_changed))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::left_press))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::right_press))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::middle_press))
            .on_mouse_move(cx.listener(Self::pointer_moved))
            .child(self.terminal_canvas(window, terminal_focused, focused, show_fit, cx))
            .when(show_fit, |d| {
                d.child(self.fit_prompt(managed_find, search_input.is_some(), cx))
            })
            .when_some(search_input, |d, input| {
                d.child(self.render_find(input, managed_find, window, cx))
            })
            .when_some(ended, |d, why| {
                d.child(status_badge().right_3().child(format!("[{why}]")))
            })
            .when_some(self.sending.last(), |d, (_, label)| {
                d.child(status_badge().left_3().child(*label))
            })
    }
}

fn status_badge() -> Div {
    div()
        .absolute()
        .bottom_2()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(crate::workspace::settings::color("raised"))
        .text_color(hsla(vt::theme().fg))
        .text_xs()
}

impl TerminalView {
    fn terminal_canvas(
        &self,
        window: &Window,
        terminal_focused: bool,
        focused: bool,
        show_fit: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let cell = cell_size(window);
        let grid = self.grid.clone();
        let grid_paint = self.grid.clone();
        let fit_view = cx.entity().downgrade();
        let selection_view = fit_view.clone();
        let (input_focus, input_view) = (self.focus.clone(), cx.entity());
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

                Self::capture_drag(selection_view, window);
                if terminal_focused {
                    window.handle_input(
                        &input_focus,
                        ElementInputHandler::new(bounds, input_view),
                        cx,
                    );
                }
            },
        )
        .size_full()
        .into_any_element()
    }

    fn fit_prompt(&self, managed_find: bool, search_open: bool, cx: &mut Context<Self>) -> Div {
        use crate::workspace::settings::color;
        div()
            .absolute()
            .top(if managed_find {
                px(52.0) + crate::workspace::settings::z(22.)
            } else if search_open {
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
            )
    }
}
