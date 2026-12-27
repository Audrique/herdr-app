//! A find bar belongs to one terminal. Keep its editor across closes, but
//! only an open bar may start a search or claim input from the terminal.
use super::{FRAME, TerminalView};
use crate::layout::SelectionOutline;
use crate::terminal::vt::{self, Rgb, SearchProgress};
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_base::input::{Input, InputEditorStyle, InputEvent, InputState};
use std::sync::atomic::Ordering;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Closed,
    Terminal,
    Editor,
    Control(Control),
}

#[derive(Clone, Copy, PartialEq)]
enum Control {
    Query,
    Older,
    Newer,
    Close,
}

impl Control {
    const ORDER: [Self; 4] = [Self::Query, Self::Older, Self::Newer, Self::Close];

    fn moved(self, delta: isize, wrap: bool) -> Self {
        let next = self as isize + delta;
        let count = Self::ORDER.len() as isize;
        let index = if wrap {
            next.rem_euclid(count)
        } else {
            next.clamp(0, count - 1)
        };
        Self::ORDER[index as usize]
    }
}

pub(super) struct FindBar {
    target: Target,
    nav: FocusHandle,
    first: Option<Keystroke>,
    outline: Option<(f32, SelectionOutline)>,
    pub(super) query: String,
    pub(super) input: Option<Entity<InputState>>,
    pending: Option<bool>,
    task: Option<Task<()>>,
}

impl FindBar {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            target: Target::Closed,
            nav: cx.focus_handle(),
            first: None,
            outline: None,
            query: String::new(),
            input: None,
            pending: None,
            task: None,
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.target != Target::Closed
    }

    pub(super) fn visible_input(&self) -> Option<Entity<InputState>> {
        self.input.as_ref().filter(|_| self.is_open()).cloned()
    }

    fn control(&self) -> Option<Control> {
        match self.target {
            Target::Control(control) => Some(control),
            _ => None,
        }
    }

    pub(super) fn terminal_focused(&mut self) {
        if self.is_open() {
            self.target = Target::Terminal;
            self.first = None;
        }
    }

    pub(super) fn controls_focused(&self, window: &Window) -> bool {
        self.nav.is_focused(window)
    }

    pub(super) fn focus_controls(&mut self, window: &mut Window, cx: &mut App) {
        self.first = None;
        self.target = Target::Control(self.control().unwrap_or(Control::Query));
        self.nav.focus(window, cx);
    }

    fn label(&self, search_progress: SearchProgress) -> String {
        if self.query.is_empty() {
            String::new()
        } else if !search_progress.complete {
            if search_progress.total == 0 {
                "Searching…".to_owned()
            } else {
                format!("{}+", search_progress.total)
            }
        } else if search_progress.total == 0 {
            "No matches".to_owned()
        } else if let Some(selected) = search_progress.selected {
            format!("{} / {}", selected + 1, search_progress.total)
        } else {
            format!("{} matches", search_progress.total)
        }
    }
}

impl TerminalView {
    pub fn focus_target(&self, cx: &App) -> FocusHandle {
        match self.find.target {
            Target::Control(_) => self.find.nav.clone(),
            Target::Editor => self.find.input.as_ref().map_or_else(
                || self.focus.clone(),
                |input| input.read(cx).focus_handle(cx),
            ),
            _ => self.focus.clone(),
        }
    }

    pub fn find_field_focused(&self, window: &Window, cx: &App) -> bool {
        self.find.is_open()
            && (self.find.controls_focused(window)
                || self
                    .find
                    .input
                    .as_ref()
                    .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window)))
    }

    pub fn open_search(
        &mut self,
        outline: Option<(f32, SelectionOutline)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.find.outline = outline;
        let reopening = !self.find.is_open();
        let input = if let Some(input) = self.find.input.clone() {
            input
        } else {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find in terminal"));
            cx.subscribe(&input, |this, input, event: &InputEvent, cx| match event {
                _ if !this.find.is_open() => {}
                InputEvent::Change => this.update_query(input.read(cx).value().to_string(), cx),
                InputEvent::PressEnter { shift, .. } => this.queue_search_navigation(*shift, cx),
                InputEvent::Focus => {
                    this.find.target = Target::Editor;
                    this.find.first = None;
                    cx.notify();
                }
                _ => {}
            })
            .detach();
            self.find.input = Some(input.clone());
            input
        };
        // Re-applied on every open, so a theme change while the bar was closed
        // doesn't leave the field with the old colors.
        input.update(cx, |state, _| state.set_editor_style(find_input_style()));

        self.find.target = Target::Editor;
        self.find.first = None;
        self.update_query(input.read(cx).value().to_string(), cx);
        self.focus_search_input(window, cx);
        if reopening && !self.find.query.is_empty() {
            input.update(cx, |state, cx| state.select_all(window, cx));
        }
    }

    fn update_query(&mut self, query: String, cx: &mut Context<Self>) {
        self.find.query = query;
        self.find.pending = None;
        self.grid.borrow_mut().vt.start_search(&self.find.query);
        if self.find.query.is_empty() {
            self.find.task.take();
        } else {
            self.ensure_search_task(cx);
        }
        cx.notify();
    }

    fn focus_search_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = &self.find.input {
            input.update(cx, |state, cx| state.focus(window, cx));
        }
    }

    pub(super) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.target = Target::Closed;
        self.find.first = None;
        self.find.pending = None;
        self.find.task.take();
        self.grid.borrow_mut().vt.clear_search();
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn queue_search_navigation(&mut self, previous: bool, cx: &mut Context<Self>) {
        if !self.find.is_open() || self.find.query.is_empty() {
            return;
        }
        if self.grid.borrow().vt.search_progress().complete {
            self.find.pending = None;
            if self.grid.borrow_mut().vt.search_navigate(previous) {
                self.publish_scroll_if_changed(cx);
                cx.notify();
            }
        } else {
            self.find.pending = Some(previous);
            self.ensure_search_task(cx);
        }
    }

    fn ensure_search_task(&mut self, cx: &mut Context<Self>) {
        if !self.find.is_open() || self.find.query.is_empty() || self.find.task.is_some() {
            return;
        }
        self.find.task = Some(cx.spawn(async move |this, cx| {
            loop {
                let delay = this
                    .update(cx, |this, cx| {
                        if !this.find.is_open() {
                            return None;
                        }
                        if this.shown_in.get() != FRAME.load(Ordering::Relaxed) {
                            return Some(Duration::from_millis(250));
                        }
                        let mut grid = this.grid.borrow_mut();
                        let mut changed = grid.vt.progress_search();
                        if grid.vt.search_progress().complete
                            && let Some(previous) = this.find.pending.take()
                        {
                            changed |= grid.vt.search_navigate(previous);
                        }
                        let busy =
                            !grid.vt.search_progress().complete || this.find.pending.is_some();
                        drop(grid);
                        if changed {
                            this.publish_scroll_if_changed(cx);
                            cx.notify();
                        }
                        Some(if busy {
                            Duration::from_millis(33)
                        } else {
                            Duration::from_millis(200)
                        })
                    })
                    .unwrap_or(None);
                let Some(delay) = delay else { break };
                cx.background_executor().timer(delay).await;
            }
        }));
    }

    pub(super) fn find_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = crate::keys::dialog::action(cx, &ev.keystroke);
        if action == Some("cancel") {
            self.close_search(window, cx);
            cx.stop_propagation();
            return;
        }
        if !self.find.nav.is_focused(window) {
            // A focused editor handles text and submissions. Keep its
            // keystrokes out of the shell running in this terminal.
            return;
        }
        let pending = self.find.first.take();
        let at = self.find.control().unwrap_or(Control::Query);
        match action {
            Some("row-end" | "last") => self.find.target = Target::Control(Control::Close),
            Some("row-start") => self.find.target = Target::Control(Control::Query),
            Some("first") if ev.is_held => self.find.first = pending,
            Some("first") if pending.as_ref() == Some(&ev.keystroke) => {
                self.find.target = Target::Control(Control::Query)
            }
            Some("first") => self.find.first = Some(ev.keystroke.clone()),
            Some("left") => self.find.target = Target::Control(at.moved(-1, false)),
            Some("right") => self.find.target = Target::Control(at.moved(1, false)),
            Some("next") => self.find.target = Target::Control(at.moved(1, true)),
            Some("previous") => self.find.target = Target::Control(at.moved(-1, true)),
            Some("edit") if at == Control::Query && !ev.is_held => {
                self.focus_search_input(window, cx)
            }
            Some("pick") if at == Control::Close && !ev.is_held => self.close_search(window, cx),
            Some("pick") if at != Control::Close => {
                self.queue_search_navigation(at == Control::Newer, cx)
            }
            Some("up") => self.queue_search_navigation(false, cx),
            Some("down") => self.queue_search_navigation(true, cx),
            _ => {}
        }
        cx.notify();
        cx.stop_propagation();
    }

    pub(super) fn render_find(
        &self,
        input: Entity<InputState>,
        managed_find: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let address = &self.address;
        let control = self
            .find
            .control()
            .filter(|_| self.find.controls_focused(window));
        let search_label = self.find.label(self.grid.borrow().vt.search_progress());
        let (stroke, color) = self
            .find
            .outline
            .as_ref()
            .map(|(width, style)| {
                let color = if control.is_some() {
                    &style.whistle_color
                } else {
                    &style.type_color
                };
                (
                    crate::workspace::settings::z(*width),
                    crate::workspace::settings::color_or_literal(color),
                )
            })
            .unwrap_or_else(|| (px(1.), crate::workspace::settings::color("accent")));
        let button = |target, id: &'static str, selector: &'static str, label: &'static str| {
            div()
                .id(SharedString::from(format!("find-{id}-{address}")))
                .debug_selector(move || selector.to_owned())
                .when(control == Some(target), |d| {
                    d.border(stroke).border_color(color)
                })
                .flex_none()
                .ml_1()
                .w(px(26.0))
                .h(px(26.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .hover(|d| d.bg(crate::workspace::settings::color("hover")))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    if target == Control::Close {
                        this.close_search(window, cx);
                    } else {
                        this.queue_search_navigation(target == Control::Newer, cx);
                        this.focus_search_input(window, cx);
                    }
                }))
                .child(label)
        };
        div()
            .flex()
            .flex_col()
            .id(SharedString::from(format!("find-bar-{address}")))
            .debug_selector(|| "find-bar".to_owned())
            .track_focus(&self.find.nav)
            .absolute()
            .top_2()
            .left_0()
            .right_0()
            .ml_auto()
            .mr_2()
            .max_w(px(460.0))
            .overflow_hidden()
            .rounded_md()
            .border_1()
            .border_color(crate::workspace::settings::color("border"))
            .bg(crate::workspace::settings::color("popover"))
            .shadow_md()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .min_h(px(36.))
                    .w_full()
                    .items_center()
                    .justify_end()
                    .px_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(48.0))
                            .self_stretch()
                            .when(
                                managed_find
                                    && control.is_none_or(|target| target == Control::Query),
                                |d| d.border(stroke).border_color(color),
                            )
                            .child(Input::new(&input)),
                    )
                    .when(!search_label.is_empty(), |bar| {
                        bar.child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_initial()
                                .min_w_0()
                                .overflow_hidden()
                                // Keep the preferred slot and its gap shrinkable together.
                                .child(div().ml_1().w(px(58.0)).h_0())
                                .child(
                                    div()
                                        .pl_1()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .text_xs()
                                        .text_color(crate::workspace::settings::color("muted"))
                                        .child(search_label),
                                ),
                        )
                    })
                    .child(button(Control::Older, "next", "find-up", "↑"))
                    .child(button(Control::Newer, "prev", "find-down", "↓"))
                    .child(button(Control::Close, "close", "find-close", "×")),
            )
            .when(managed_find, |bar| {
                // Use the same mode colors and contrast as the dialog footer.
                let fill = Rgba::from(color);
                let channel = |v: f32| (v * 255.).round() as u8;
                let fill = Rgb(channel(fill.r), channel(fill.g), channel(fill.b));
                let ink =
                    if vt::contrast(fill, Rgb(0, 0, 0)) >= vt::contrast(fill, Rgb(255, 255, 255)) {
                        rgb(0x000000)
                    } else {
                        rgb(0xffffff)
                    };
                bar.child(
                    div()
                        .flex_none()
                        .w_full()
                        .h(crate::workspace::settings::z(22.))
                        .flex()
                        .items_center()
                        .gap(crate::workspace::settings::z(10.))
                        .px(crate::workspace::settings::z(10.))
                        .overflow_hidden()
                        .text_size(crate::workspace::settings::z(11.5))
                        .bg(color)
                        .text_color(ink)
                        .child(
                            div()
                                .flex_none()
                                .font_weight(FontWeight::BOLD)
                                .child(if control.is_some() { "WHISTLE" } else { "TYPE" }),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(crate::keys::dialog::find_hint(
                                    cx,
                                    control.map(|target| target as usize),
                                )),
                        ),
                )
            })
    }
}

/// The find field's editor colors, following the theme at open time.
fn find_input_style() -> InputEditorStyle {
    InputEditorStyle {
        foreground: crate::workspace::settings::color("foreground"),
        muted_foreground: crate::workspace::settings::color("muted"),
        background: crate::workspace::settings::color("input"),
        border: crate::workspace::settings::color("border"),
        selection: crate::workspace::settings::color("selection"),
        caret: crate::workspace::settings::color("foreground"),
        ..InputEditorStyle::default()
    }
}
