//! Inline renderers own one frame of child handlers. Text events use the
//! regular event scope and drain promise jobs only after dispatch.
pub(in crate::quickjs) mod data;
#[cfg(test)]
mod tests;

use crate::{
    components::input_tokens::Data,
    quickjs::{
        ShellRuntime,
        elements::{element_id, recording::TemporarySpecArena},
        execution::context::{ContextBinding, context_object},
    },
    runtime::scope::ScopePhase,
    view::spec::CallbackId,
};
use anyhow::Result;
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

    pub(crate) fn render_token(
        self: &Rc<Self>,
        id: CallbackId,
        data: Data,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Option<gpui::AnyElement>> {
        self.metrics.time_frame_script(|| {
            let call = self.enter_callback(id, ScopePhase::Layout, window, cx)?;
            let temporary = TemporarySpecArena::enter(self);
            let recording = temporary.record_interactive()?;
            let root = self.with_js(|ctx| {
                let handler = call.entry.value.clone().restore(ctx)?;
                let value: Value = handler.call((
                    data,
                    context_object(ctx, ContextBinding::Call(call.generation))?,
                ))?;
                if value.is_null() || value.is_undefined() {
                    Ok(None)
                } else {
                    element_id(ctx, &value).map(Some)
                }
            })?;
            let Some(root) = root else { return Ok(None) };
            let arena = temporary.finish();
            let snapshot = recording.publish(root, arena);
            let element =
                crate::materialize::materialize_subtree(self, snapshot.arena(), root, window, cx);
            use gpui::{InteractiveElement as _, IntoElement as _, ParentElement as _};
            // The frame's event table holds the lease until the next frame replaces it.
            Ok(Some(
                gpui::div()
                    .child(element)
                    .on_mouse_move(move |_, _, _| {
                        let _ = &snapshot;
                    })
                    .into_any_element(),
            ))
        })
    }
}
