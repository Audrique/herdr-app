//! The native window owns focus, overlay order and shared selection.
//! Script bindings check call phase before handing changes to the root.
mod modals;
#[cfg(test)]
mod tests;
mod toasts;

use crate::view::ScriptView;
use gpui::{
    Anchor, AnyElement, AnyView, App, AppContext as _, ClipboardItem, Context, ElementId, Entity,
    Global, InteractiveElement as _, IntoElement, KeyBinding, MouseButton, MouseDownEvent,
    ParentElement as _, Render, StyleRefinement, Styled as _, Window, actions, div,
    prelude::FluentBuilder as _, px,
};
use gpui_base::{
    TextSelection, TextSelectionLayer, Theme, TooltipOverlay, TooltipTransition, active_focus_trap,
    animation::{EffectTransition, ease_in_out_cubic, ease_out_cubic},
};
pub use modals::DialogOptions;
use modals::Layer;
use std::{path::PathBuf, time::Duration};
use toasts::Toasts;
pub use toasts::{ToastLevel, ToastRequest};

actions!(shell_root, [Tab, TabPrev, Copy]);

const CONTEXT: &str = "ShellRoot";

/// Paints content, one sheet, dialogs in opening order, toasts, tooltips and the HUD.
/// Only the top dialog owns dismissal and focus. Tab stays in the active focus trap.
pub struct ShellRoot {
    content: AnyView,
    application: Option<MountedApplication>,
    dialogs: Vec<Layer<DialogOptions>>,
    sheet: Option<Layer<gpui_base::Placement>>,
    toasts: Toasts,
    tooltip_overlay: Entity<TooltipOverlay>,
    fps_hud: Option<FpsHudRequest>,
    fit_content: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FpsHudRequest {
    /// Corner or edge of the window.
    pub anchor: Anchor,
    /// The per-frame budget the HUD grades frame cost against. `None` keeps
    /// the HUD's own default.
    pub frame_budget: Option<Duration>,
}

impl Default for FpsHudRequest {
    fn default() -> Self {
        Self {
            anchor: Anchor::TopRight,
            frame_budget: None,
        }
    }
}

#[derive(Clone)]
pub(crate) struct MountedApplication {
    pub(crate) view: gpui::Entity<ScriptView>,
    pub(crate) root: PathBuf,
    pub(crate) entry: String,
}
struct KeyBindingsInstalled;

impl Global for KeyBindingsInstalled {}

impl ShellRoot {
    /// Hosts script and native views, including a failed mount's error view.
    pub fn new(content: AnyView, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        install_key_bindings(cx);

        Self {
            content,
            application: None,
            dialogs: Vec::new(),
            sheet: None,
            toasts: Toasts::new(cx),
            tooltip_overlay: cx.new(|_| TooltipOverlay::new().render_with(render_tooltip)),
            fps_hud: None,
            fit_content: false,
        }
    }

    /// Floating views size to their content inside the available height.
    pub fn set_fit_content(&mut self, fit: bool, cx: &mut Context<Self>) {
        if self.fit_content != fit {
            self.fit_content = fit;
            cx.notify();
        }
    }

    pub(crate) fn with_application(
        view: gpui::Entity<ScriptView>,
        root: PathBuf,
        entry: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut shell_root = Self::new(view.clone().into(), window, cx);
        shell_root.application = Some(MountedApplication { view, root, entry });
        // A reload replaces the script behind this entity. Retire the object it
        // owns at release, even if a rendered frame still holds the view.
        cx.on_release(|root, cx| {
            if let Some(app) = root.application.take() {
                ScriptView::release_root(&app.view, cx);
            }
        })
        .detach();
        shell_root
    }

    /// Returns None when the host uses a different window root.
    pub fn update<R>(
        window: &mut Window,
        cx: &mut App,
        f: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) -> R,
    ) -> Option<R> {
        let root = window.root::<Self>().flatten()?;
        Some(root.update(cx, |root, cx| f(root, window, cx)))
    }

    pub fn tooltip_overlay(window: &mut Window, cx: &mut App) -> Option<Entity<TooltipOverlay>> {
        let root = window.root::<Self>().flatten()?;
        Some(root.read(cx).tooltip_overlay.clone())
    }

    /// The view this window was opened with, below every overlay.
    pub fn content(&self) -> &AnyView {
        &self.content
    }

    pub(crate) fn application(&self) -> Option<&MountedApplication> {
        self.application.as_ref()
    }

    /// Reconfiguring or hiding the HUD preserves this window's frame history.
    pub fn show_fps_monitor(&mut self, request: FpsHudRequest, cx: &mut Context<Self>) {
        self.fps_hud = Some(request);
        cx.notify();
    }

    pub fn hide_fps_monitor(&mut self, cx: &mut Context<Self>) -> bool {
        let was_visible = self.fps_hud.take().is_some();
        if was_visible {
            cx.notify();
        }
        was_visible
    }

    /// Whether the performance HUD is up.
    pub fn fps_monitor_visible(&self) -> bool {
        self.fps_hud.is_some()
    }

    fn fps_layer(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui_fps::FpsOverlay> {
        let request = self.fps_hud?;
        let mut overlay = gpui_fps::fps_monitor(window, cx).anchor(request.anchor);
        if let Some(budget) = request.frame_budget {
            overlay = overlay.frame_budget(budget);
        }
        Some(overlay)
    }

    fn on_action_tab(&mut self, _: &Tab, window: &mut Window, cx: &mut Context<Self>) {
        cycle_focus(true, window, cx);
    }

    fn on_action_tab_prev(&mut self, _: &TabPrev, window: &mut Window, cx: &mut Context<Self>) {
        cycle_focus(false, window, cx);
    }

    // A field claims a press by preventing the default. Keep focus inside
    // modal traps even when the press misses the field.
    fn blur_on_background_press(
        _: &mut Self,
        _: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.default_prevented() {
            return;
        }
        if window.focused(cx).is_none() {
            return;
        }
        if active_focus_trap(window, cx).is_some() {
            return;
        }
        window.blur(cx);
    }
}

impl Render for ShellRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.prepare_layers(window, cx);
        let tokens = Theme::global(cx).tokens;
        let (colors, radius, spacing) = (tokens.colors, tokens.radius, tokens.spacing);

        let root = div()
            .id("shell-root")
            .text_size(tokens.typography.md.size)
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::on_action_tab))
            .on_action(cx.listener(Self::on_action_tab_prev))
            .on_action(cx.listener(|_, _: &Copy, window, cx| {
                let text = TextSelection::selected_text(window, cx).trim().to_owned();
                if text.is_empty() {
                    cx.propagate();
                } else {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(Self::blur_on_background_press),
            )
            .relative()
            .when(!self.fit_content, |root| root.size_full())
            // A floating view must be able to shrink and scroll. Its host supplies the background.
            .when(self.fit_content, |root| root.flex().flex_col().min_h_0())
            .text_color(colors.foreground)
            .child(TextSelectionLayer)
            .child(if self.fit_content {
                self.content.clone().into_any_element()
            } else {
                self.content
                    .clone()
                    .cached(StyleRefinement::default().size_full())
                    .into_any_element()
            })
            .children(self.sheet_layer(&colors, &spacing, cx))
            .children(self.dialog_layer(&colors, &radius, &spacing, cx))
            .child(self.toast_layer(&colors, &radius, &spacing, cx))
            .child(self.tooltip_overlay.clone())
            .children(self.fps_layer(window, cx));
        TextSelection::boundary(cx.entity_id(), root)
    }
}

const TOOLTIP_ENTER: Duration = Duration::from_millis(150);

const TOOLTIP_SLIDE: Duration = Duration::from_millis(200);

const TOOLTIP_SAME_ROW: gpui::Pixels = px(10.);

fn render_tooltip(
    content: AnyView,
    transition: TooltipTransition,
    _: &mut Window,
    _: &mut App,
) -> AnyElement {
    div().child(content).map(|element| match transition {
        TooltipTransition::Switch {
            epoch,
            previous,
            current,
        } => {
            if (current.origin.y - previous.origin.y).abs() >= TOOLTIP_SAME_ROW {
                return element.into_any_element();
            }
            let travelled = current.center().x - previous.center().x;
            EffectTransition::new(TOOLTIP_SLIDE)
                .ease(ease_in_out_cubic)
                .slide_x(-travelled, px(0.))
                .apply(
                    element,
                    ElementId::NamedInteger("shell-tooltip-slide".into(), epoch as u64),
                )
                .into_any_element()
        }
        TooltipTransition::Enter { epoch } => EffectTransition::new(TOOLTIP_ENTER)
            .ease(ease_out_cubic)
            .slide_y(px(4.), px(0.))
            .fade(0.0, 1.0)
            .apply(
                element,
                ElementId::NamedInteger("shell-tooltip-enter".into(), epoch as u64),
            )
            .into_any_element(),
    })
}
/// Binds root navigation and selected-text copy once per `App`.
fn install_key_bindings(cx: &mut App) {
    if cx.has_global::<KeyBindingsInstalled>() {
        return;
    }
    cx.bind_keys([
        KeyBinding::new("tab", Tab, Some(CONTEXT)),
        KeyBinding::new("shift-tab", TabPrev, Some(CONTEXT)),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-c", Copy, Some(CONTEXT)),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-c", Copy, Some(CONTEXT)),
    ]);
    cx.set_global(KeyBindingsInstalled);
}

// GPUI traversal spans the window. Wrap back into the trap, or stop if
// there is no focusable child.
fn cycle_focus(forward: bool, window: &mut Window, cx: &mut App) {
    let step = |window: &mut Window, cx: &mut App| {
        if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
    };

    let Some(trap) = active_focus_trap(window, cx) else {
        step(window, cx);
        return;
    };

    let before = window.focused(cx);
    step(window, cx);

    // A generous bound on the focusable elements in one window; reaching it
    // means the trap has none, not that the window is unusually deep.
    const MAX_STEPS: usize = 100;
    let mut steps = 0;
    while !trap.contains_focused(window, cx) && steps < MAX_STEPS {
        step(window, cx);
        steps += 1;
        if window.focused(cx) == before {
            break;
        }
    }
}
