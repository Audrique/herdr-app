//! Build the label on hover and reuse it across frames. Embedded views use
//! the host window overlay. A shell root manages its own tooltip requests.

use std::{cell::Cell, rc::Rc};

use gpui::{
    AppContext as _, Bounds, Context, IntoElement, MouseButton, ParentElement, Pixels, Render,
    SharedString, StatefulInteractiveElement, Styled as _, Window,
};
use gpui_base::{ElementExt as _, Theme, Tooltip, TooltipRequest};

use crate::{materialize::Behavior, view::root::ShellRoot, view::spec::Component};

/// The view a string tooltip is shown as.
///
/// Base's `Tooltip` carries the role and nothing else, which is the boundary
/// working as intended: the box, the palette and the spacing are the
/// application's, and for a script application the shell is the application.
/// The tokens are read in `render` rather than captured at construction so that
/// a tooltip left up across a theme switch repaints in the new palette.
struct TooltipLabel {
    text: SharedString,
}

impl Render for TooltipLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = Theme::global(cx).tokens;
        let (colors, radius, spacing) = (tokens.colors, tokens.radius, tokens.spacing);

        Tooltip::new("shell-tooltip")
            // The positioner puts the box against the trigger; this is the gap
            // between the two, and it belongs to the content because the
            // positioner has no spacing of its own.
            .m(spacing.xs)
            .px(spacing.sm)
            .py(spacing.xxs)
            .bg(colors.surface)
            .text_color(colors.surface_foreground)
            .border_1()
            .border_color(colors.border)
            .rounded(radius.md)
            .text_sm()
            .child(self.text.clone())
    }
}

/// Wires the hover trigger, when the script asked for one.
///
/// Takes the whole [`Behavior`] rather than the text so that an element with no
/// `tooltip` pays nothing: the listeners, the prepaint canvas and the shared
/// cell are all built only on the branch that has something to show.
pub(in crate::materialize) fn with_tooltip<E>(element: E, behavior: &Behavior, window: &Window) -> E
where
    E: StatefulInteractiveElement + ParentElement,
{
    let Some(text) = behavior.tooltip.clone() else {
        return element;
    };

    if window.root::<ShellRoot>().flatten().is_none() {
        return element
            .tooltip(move |_, cx| cx.new(|_| TooltipLabel { text: text.clone() }).into());
    }

    // The trigger's own box, written during prepaint and read when the pointer
    // arrives. A cell rather than a value because the two happen in different
    // passes: layout resolves the box, and the hover that needs it comes some
    // frames later.
    let trigger_bounds: Rc<Cell<Bounds<Pixels>>> = Rc::new(Cell::new(Bounds::default()));
    let writer = Rc::clone(&trigger_bounds);

    element
        .on_prepaint(move |bounds, _, _| writer.set(bounds))
        .on_hover(move |hovered, window, cx| {
            let Some(overlay) = ShellRoot::tooltip_overlay(window, cx) else {
                // No overlay layer means the window's first view is not a
                // `ShellRoot`, which is a host wiring mistake rather than a
                // script one — and one the window announces loudly elsewhere.
                return;
            };
            if !*hovered {
                overlay.update(cx, |overlay, cx| overlay.request_hide(window, cx));
                return;
            }

            // Built here, not in the builder closure: the overlay calls that
            // closure once per frame, so constructing the view inside it would
            // create — and strand — a fresh entity on every frame the tooltip
            // is up.
            let label = cx.new(|_| TooltipLabel { text: text.clone() });
            let request =
                TooltipRequest::new(trigger_bounds.get(), move |_, _| label.clone().into());
            overlay.update(cx, |overlay, cx| overlay.request_show(request, window, cx));
        })
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            if let Some(overlay) = ShellRoot::tooltip_overlay(window, cx) {
                // `hide`, not `request_hide`: the grace period exists so that
                // moving between two triggers does not flash, and a press is
                // not that. The label has served its purpose the moment the
                // control is used.
                overlay.update(cx, |overlay, cx| overlay.hide(cx));
            }
        })
}

/// Reports a `tooltip` on a component that cannot carry the listeners.
///
/// Called once from [`materialize_node`](crate::materialize), which is the last
/// place the component and its behavior are together, rather than from each
/// component that does not support it — the list of those is every component
/// there is, and it grows with each one bound.
pub(in crate::materialize) fn warn_unhonoured_tooltip(component: &Component, behavior: &Behavior) {
    if behavior.tooltip.is_none() || honours_tooltip(component) {
        return;
    }
    tracing::warn!(
        "`tooltip` is not wired on a {}: it needs an element the shell owns the hover \
         listeners of, which today is a plain `div`, `h_flex` or `v_flex` and a `Button`. \
         Wrap it and write `tooltip` on the wrapper",
        component.name()
    );
}

/// The components [`with_tooltip`] is applied to.
///
/// Kept to the two that cover the case: a `Button`, which is what an icon-only
/// control is, and a plain element, which is how a script gives one to anything
/// else. Widening this is adding one call per component, not a new mechanism.
fn honours_tooltip(component: &Component) -> bool {
    matches!(
        component,
        Component::Div | Component::HFlex | Component::VFlex | Component::Button(_)
    )
}
