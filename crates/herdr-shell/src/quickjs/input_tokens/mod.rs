//! Inline renderers own one frame of child handlers. Text events use the
//! regular event scope and drain promise jobs only after dispatch.
pub(in crate::quickjs) mod data;
#[cfg(test)]
mod tests;

use crate::{components::input_tokens::Data, quickjs::ShellRuntime, view::spec::CallbackId};
use gpui::{App, Window};
use rquickjs::{Ctx, Exception, Result as JsResult, Value};
use std::rc::Rc;

fn check_event_result(ctx: &Ctx<'_>, value: Value<'_>) -> JsResult<()> {
    if value.is_null()
        || value.is_undefined()
        || value.is_bool()
        || value.is_string()
        || value.as_number().is_some_and(f64::is_finite)
    {
        Ok(())
    } else {
        Err(Exception::throw_type(
            ctx,
            "token callbacks may only return null, boolean, finite number, or string",
        ))
    }
}

impl ShellRuntime {
    pub(crate) fn dispatch_token(
        self: &Rc<Self>,
        id: CallbackId,
        data: Data,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_event(id, "inline token", window, cx, |ctx, handler, context| {
            check_event_result(ctx, handler.call((data, context))?)
        });
    }
}
