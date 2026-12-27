//! GPUI stores token presentation on the input state. Every callback must
//! refer back to that state weakly or it survives the enclosing view.

use crate::{
    components::input_tokens::{self, Data},
    quickjs::ShellRuntime,
    view::spec::CallbackId,
};
use gpui::{AnyElement, App, Entity, IntoElement as _, ParentElement as _, Window, div};
use gpui_base::input::{InlineTokenContext, InputBaseState, InputModeKind, Rope};
use std::rc::Rc;

pub(super) fn renderer<M: InputModeKind>(
    state: &Entity<InputBaseState<M>>,
    runtime: &Rc<ShellRuntime>,
    id: CallbackId,
) -> impl Fn(&InlineTokenContext, &mut Window, &mut App) -> AnyElement + use<M> {
    let owner = state.downgrade();
    let runtime = Rc::downgrade(runtime);
    move |token, window, cx| {
        if let (Some(state), Some(runtime)) = (owner.upgrade(), runtime.upgrade()) {
            let data = input_tokens::context_data(token, state.read(cx).text());
            match crate::materialize::render_token(&runtime, id, data, window, cx) {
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
    runtime: &Rc<ShellRuntime>,
    id: CallbackId,
    payload: fn(&E, &Rope) -> Data,
) -> impl Fn(&E, &mut Window, &mut App) + use<M, E> {
    let owner = state.downgrade();
    let runtime = Rc::downgrade(runtime);
    move |event, window, cx| {
        let (Some(state), Some(runtime)) = (owner.upgrade(), runtime.upgrade()) else {
            return;
        };
        let data = payload(event, state.read(cx).text());
        runtime.dispatch_token(id, data, window, cx);
    }
}
