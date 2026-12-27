use super::ShellRoot;
use gpui::{
    Anchor, App, ClickEvent, Context, FocusHandle, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    deferred, div, px,
};
use gpui_base::{
    ColorTokens, POPUP_PRIORITY, RadiusTokens, SpacingTokens, StyledExt as _, Toast, ToastManager,
    ToastMotion, ToastOptions, ToastStack, ToastStackState,
};
use std::time::Duration;

const TOAST_TICK: Duration = Duration::from_millis(50);
const TOAST_VISIBLE_LIMIT: usize = 3;
const TOAST_PRIORITY: usize = POPUP_PRIORITY + 1;
const TOAST_WIDTH: gpui::Pixels = px(320.);

pub(super) struct Toasts {
    entries: ToastManager<SharedString, ToastRequest>,
    state: ToastStackState,
    focus: FocusHandle,
    next_id: u64,
    running: bool,
}

impl Toasts {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            entries: ToastManager::new(ToastMotion::sonner()),
            state: ToastStackState::default(),
            focus: cx.focus_handle().tab_stop(true),
            next_id: 0,
            running: false,
        }
    }

    fn fresh_id(&mut self) -> SharedString {
        loop {
            self.next_id += 1;
            let id = SharedString::from(format!("shell-toast-{}", self.next_id));
            if self.entries.get(&id).is_none() {
                return id;
            }
        }
    }
}

impl ShellRoot {
    /// Includes toasts completing their exit.
    pub fn toast_count(&self) -> usize {
        self.toasts.entries.len()
    }

    /// Returns the ID used for replacement and dismissal.
    pub fn push_toast(
        &mut self,
        toast: ToastRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> SharedString {
        let id = toast.id.clone().unwrap_or_else(|| self.toasts.fresh_id());
        let options = ToastOptions {
            timeout: toast.timeout,
        };
        self.toasts
            .entries
            .push(id.clone(), toast, options, cx.background_executor().now());
        self.start_toast_clock(window, cx);
        cx.notify();
        id
    }

    /// True only when this call started the exit transition.
    pub fn remove_toast(&mut self, id: impl Into<SharedString>, cx: &mut Context<Self>) -> bool {
        let dismissed = self
            .toasts
            .entries
            .dismiss(&id.into(), cx.background_executor().now());
        if dismissed {
            cx.notify();
        }
        dismissed
    }

    /// Counts only newly dismissed toasts, including ones below the visible limit.
    pub fn clear_toasts(&mut self, cx: &mut Context<Self>) -> usize {
        let count = self
            .toasts
            .entries
            .dismiss_all(cx.background_executor().now())
            .len();
        if count > 0 {
            cx.notify();
        }
        count
    }

    pub fn toast_clock_running(&self) -> bool {
        self.toasts.running
    }

    fn start_toast_clock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.toasts.running {
            return;
        }
        self.toasts.running = true;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TOAST_TICK).await;
                let more = this.update(cx, |this, cx| {
                    this.advance_toasts(cx);
                    this.toasts.running = !this.toasts.entries.is_empty();
                    this.toasts.running
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn advance_toasts(&mut self, cx: &mut Context<Self>) {
        // Timers pause while the user is reading the stack, not while the window
        // is inactive: a visible side-by-side window would hold its toasts forever.
        let paused = self.toasts.state.is_expanded();
        if self
            .toasts
            .entries
            .advance(cx.background_executor().now(), paused)
            .changed
        {
            cx.notify();
        }
    }

    pub(super) fn toast_layer(
        &self,
        colors: &ColorTokens,
        radius: &RadiusTokens,
        spacing: &SpacingTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        deferred(
            self.toasts
                .entries
                .visible(TOAST_VISIBLE_LIMIT)
                .fold(
                    ToastStack::new("shell-toasts", self.toasts.state.clone()),
                    |stack, (id, toast, status)| {
                        let dismiss_id = id.clone();
                        stack.item(
                            id.clone(),
                            Toast::new(id.clone())
                                .transition_status(status)
                                .occlude()
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.remove_toast(dismiss_id.clone(), cx);
                                }))
                                .v_flex()
                                .gap(spacing.xxs)
                                .p(spacing.md)
                                .rounded(radius.md)
                                .bg(colors.surface)
                                .text_color(colors.surface_foreground)
                                .border_1()
                                .border_color(level_color(toast.level, colors))
                                .child(toast.title.clone())
                                .children(toast.description.clone().map(|description| {
                                    div().text_color(colors.muted_foreground).child(description)
                                })),
                        )
                    },
                )
                .placement(Anchor::TopRight)
                .focus_handle(self.toasts.focus.clone())
                .v_flex()
                .absolute()
                .top(spacing.lg)
                .right(spacing.lg)
                .w(TOAST_WIDTH),
        )
        .with_priority(TOAST_PRIORITY)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ToastLevel {
    #[default]
    Info,
    Success,
    Warning,
    Error,
}

impl ToastLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            ToastLevel::Info => "info",
            ToastLevel::Success => "success",
            ToastLevel::Warning => "warning",
            ToastLevel::Error => "error",
        }
    }

    pub(crate) const ALL: [Self; 4] = [Self::Info, Self::Success, Self::Warning, Self::Error];

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.as_str() == name)
    }
}

#[derive(Clone, Debug)]
pub struct ToastRequest {
    title: SharedString,
    description: Option<SharedString>,
    level: ToastLevel,
    /// `None` means the toast stays until it is dismissed.
    timeout: Option<Duration>,
    /// Reusing an ID replaces the previous toast.
    id: Option<SharedString>,
}

impl ToastRequest {
    /// A toast with the default level and timeout.
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            description: None,
            level: ToastLevel::default(),
            timeout: Some(Self::DEFAULT_TIMEOUT),
            id: None,
        }
    }

    pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);

    /// Sets the secondary line shown under the title.
    pub fn with_description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Sets the urgency level.
    pub fn with_level(mut self, level: ToastLevel) -> Self {
        self.level = level;
        self
    }

    /// `None` keeps it until dismissed.
    pub fn with_timeout(mut self, timeout: Option<Duration>) -> Self {
        self.timeout = timeout;
        self
    }

    /// Sets the identity used to replace and to dismiss this toast.
    pub fn with_id(mut self, id: impl Into<SharedString>) -> Self {
        self.id = Some(id.into());
        self
    }
}

fn level_color(level: ToastLevel, colors: &ColorTokens) -> Hsla {
    match level {
        ToastLevel::Info => colors.border,
        ToastLevel::Success => colors.primary,
        ToastLevel::Warning => colors.accent_foreground,
        ToastLevel::Error => colors.destructive,
    }
}
