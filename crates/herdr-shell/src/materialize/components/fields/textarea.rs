//! The input state owns editing and focus. Align text at the top so typing
//! does not move the first line. Multiple visible rows require an explicit
//! row count or frame height.

use crate::materialize::MaterializeParts;
use std::rc::Rc;

use gpui::{
    AnyElement, InteractiveElement as _, IntoElement as _, MouseButton, ParentElement as _,
    Refineable as _, Styled as _, div,
};
use gpui_base::input::{InputBase, Textarea};

use crate::{
    materialize::{warn_unhonoured_a11y, with_active_and_focus, with_hover},
    quickjs::ShellRuntime,
    runtime::entities::EntityHandle,
};

#[inline(never)]
pub(in crate::materialize) fn textarea(
    runtime: &Rc<ShellRuntime>,
    handle: EntityHandle,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    // The keyboard belongs to the `TextareaState`, which is what the mouse
    // handler below hands it. A focus handle on the frame would be a target the
    // caret never follows.
    warn_unhonoured_a11y(&behavior, "Textarea", &[]);
    let Some(state) = runtime.entities().textarea(handle) else {
        tracing::error!("textarea handle {handle} is no longer live");
        return div().into_any_element();
    };

    let focus_target = state.clone();
    let mut frame = InputBase::new(("gpui-shell-textarea", handle))
        .flex()
        .items_start()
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
    let textarea = callbacks.apply_hover(
        callbacks.apply(
            Textarea::new(&state),
            |input, render| input.token(move |token, window, cx| render(token, window, cx)),
            |input, listen| {
                input.on_token_click(move |event, window, cx| listen(event, window, cx))
            },
        ),
        |input, listen| input.on_token_hover(move |event, window, cx| listen(event, window, cx)),
    );
    frame.child(textarea).into_any_element()
}
