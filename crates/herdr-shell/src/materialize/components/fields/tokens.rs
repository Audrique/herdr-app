//! GPUI stores token presentation on the input state. Every callback must
//! refer back to that state weakly or it survives the enclosing view.

use crate::{
    ComponentCallback, ComponentDataValue, ComponentElementCallback, components::input_tokens,
};
use gpui::{AnyElement, App, Entity, IntoElement as _, ParentElement as _, Window, div};
use gpui_base::input::{InlineTokenContext, InputBaseState, InputModeKind, Rope};

pub(super) fn renderer<M: InputModeKind>(
    state: &Entity<InputBaseState<M>>,
    callback: ComponentElementCallback,
) -> impl Fn(&InlineTokenContext, &mut Window, &mut App) -> AnyElement + use<M> {
    let owner = state.downgrade();
    move |token, window, cx| {
        if let Some(state) = owner.upgrade() {
            let data = input_tokens::context_data(token, state.read(cx).text());
            match callback.build_interactive_data_with(&[data], window, cx) {
                Ok(Some(element)) => return element,
                Ok(None) => {}
                Err(error) => tracing::error!("inline token renderer failed: {error:#}"),
            }
        }
        div()
            .child(token.token().label().clone())
            .into_any_element()
    }
}

pub(super) fn listener<M: InputModeKind, E>(
    state: &Entity<InputBaseState<M>>,
    callback: ComponentCallback,
    payload: fn(&E, &Rope) -> ComponentDataValue,
) -> impl Fn(&E, &mut Window, &mut App) + use<M, E> {
    let owner = state.downgrade();
    move |event, window, cx| {
        let Some(state) = owner.upgrade() else { return };
        let data = payload(event, state.read(cx).text());
        if let Err(error) = callback.invoke_data_with(&[data], window, cx) {
            tracing::error!("inline token callback failed: {error:#}");
        }
    }
}
