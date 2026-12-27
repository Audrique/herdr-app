pub(super) mod editor;
pub(super) mod number_input;
pub(super) mod otp_input;
pub(super) mod select;
mod tokens;

use crate::{
    ComponentCallback, ComponentElementCallback,
    components::input_tokens,
    materialize::{MaterializeParts, warn_unhonoured_a11y},
    quickjs::ShellRuntime,
    runtime::entities::EntityHandle,
};
use gpui::{
    AnyElement, InteractiveElement as _, IntoElement, MouseButton, Styled as _, div,
    prelude::FluentBuilder as _,
};
use gpui_base::input::{Input, InputBase, Textarea};
use std::rc::Rc;

// GPUI exposes the same builders on two distinct field types. The frame
// forwards padding clicks to the editor so the caret owns keyboard focus.
macro_rules! text_field {
    ($field:ident, $element:ident, $id:literal, $align:ident) => {
        #[inline(never)]
        pub(super) fn $field(
            runtime: &Rc<ShellRuntime>,
            handle: EntityHandle,
            mut parts: Box<MaterializeParts>,
        ) -> AnyElement {
            let behavior = &parts.behavior;
            warn_unhonoured_a11y(behavior, stringify!($element), &[]);
            let Some(state) = runtime.entities().$field(handle) else {
                tracing::error!("{} handle {handle} is no longer live", stringify!($field));
                return div().into_any_element();
            };

            let field = $element::new(&state)
                .when_some(behavior.token, |field, id| {
                    let callback = ComponentElementCallback::from_runtime(runtime, id);
                    field.token(tokens::renderer(&state, callback))
                })
                .when_some(behavior.on_token_click, |field, id| {
                    let callback = ComponentCallback::from_runtime(runtime, id);
                    field.on_token_click(tokens::listener(
                        &state,
                        callback,
                        input_tokens::click_data,
                    ))
                })
                .when_some(behavior.on_token_hover, |field, id| {
                    let callback = ComponentCallback::from_runtime(runtime, id);
                    field.on_token_hover(tokens::listener(
                        &state,
                        callback,
                        input_tokens::hover_data,
                    ))
                });
            let frame = InputBase::new(($id, handle))
                .flex()
                .$align()
                .w_full()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    state.update(cx, |state, cx| state.focus(window, cx));
                });
            parts.children.push(field.into_any_element());
            let frame = parts.stateful(frame);
            parts.finish(frame)
        }
    };
}

text_field!(input, Input, "gpui-shell-input", items_center);
text_field!(textarea, Textarea, "gpui-shell-textarea", items_start);
