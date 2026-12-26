pub(super) mod editor;
pub(super) mod number_input;
pub(super) mod otp_input;
pub(super) mod select;
pub(super) mod textarea;

use crate::materialize::interaction::focus::warn_unhonoured_a11y;
use crate::materialize::{MaterializeParts, with_active_and_focus, with_hover};
use crate::quickjs::ShellRuntime;
use gpui::InteractiveElement as _;
use gpui::{AnyElement, IntoElement, MouseButton, ParentElement, Refineable as _, Styled, div};
use gpui_base::input::{Input, InputBase};
use std::rc::Rc;

#[inline(never)]
pub(super) fn input(
    runtime: &Rc<ShellRuntime>,
    handle: u64,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    // An input's focus belongs to its `InputState`, which is what
    // `on_mouse_down` below hands it. A second handle on the frame
    // would be a focus target the caret never follows.
    warn_unhonoured_a11y(&behavior, "Input", &[]);
    let Some(state) = runtime.entities().input(handle) else {
        tracing::error!("input handle {handle} is no longer live");
        return div().into_any_element();
    };

    // `InputBase` rather than a bare `div`: it is the foundational input
    // frame, so it carries the input semantics, the focused state style
    // and the accessibility role that a `div` around a text run does
    // not. `Input` itself draws the text and nothing else.
    //
    // Three defaults are applied before the script's own styling, so a
    // script can override any of them but does not have to remember
    // them:
    //
    // * a centered row — otherwise the text sits at the top of whatever
    //   height the frame was given, which is what a missing `h` looks
    //   like on screen;
    // * full width, so the editable area is the frame rather than the
    //   width of the text already in it;
    // * a click anywhere in the frame focuses the input, because the
    //   padding is part of the control as far as a user is concerned.
    let focus_target = state.clone();
    let mut frame = InputBase::new(("gpui-shell-input", handle))
        .flex()
        .items_center()
        .w_full()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            focus_target.update(cx, |state, cx| state.focus(window, cx));
        });

    frame.style().refine(&refinement);
    frame.extend(children);
    let frame = with_hover(frame, &states);
    let frame = with_active_and_focus(frame, &states);
    let callbacks = crate::InlineTokenCallbacks::new(
        &state,
        behavior
            .token
            .map(|id| crate::ComponentElementCallback::from_runtime(runtime, id)),
        behavior
            .on_token_click
            .map(|id| crate::ComponentCallback::from_runtime(runtime, id)),
    )
    .with_hover(
        &state,
        behavior
            .on_token_hover
            .map(|id| crate::ComponentCallback::from_runtime(runtime, id)),
    );
    let input = callbacks.apply_hover(
        callbacks.apply(
            Input::new(&state),
            |input, render| input.token(move |token, window, cx| render(token, window, cx)),
            |input, listen| {
                input.on_token_click(move |event, window, cx| listen(event, window, cx))
            },
        ),
        |input, listen| input.on_token_hover(move |event, window, cx| listen(event, window, cx)),
    );
    frame.child(input).into_any_element()
}
