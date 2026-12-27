//! GPUI shares editing, focus and reads across its three text modes. Each
//! mode supplies a typed lookup and only its supported rich-text operations.

mod editor;
mod input;
mod textarea;

use super::{needs_call, refuse_mutation_in_render};
use crate::{
    ComponentDataValue,
    quickjs::{
        ShellRuntime,
        components::data::{DataResult, PlainDataArguments, state_operation_error},
    },
    runtime::{entities::EntityHandle, scope},
};
use gpui::{App, Entity, Window};
use gpui_base::input::{InputBaseState, InputModeKind};
use rquickjs::{Ctx, Exception, Object, Result as JsResult, function::Func};
use std::rc::Weak;

pub(super) fn install(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    input::install(globals, runtime)?;
    textarea::install(globals, runtime)?;
    editor::install(globals, runtime)
}

type Field<M> = Entity<InputBaseState<M>>;
type Lookup<M> = fn(&Ctx<'_>, &Weak<ShellRuntime>, EntityHandle) -> JsResult<Field<M>>;
type Edit<M> = fn(
    &Field<M>,
    &str,
    &[ComponentDataValue],
    &mut Window,
    &mut App,
) -> anyhow::Result<ComponentDataValue>;

fn bind<M: InputModeKind>(
    globals: &Object<'_>,
    runtime: &Weak<ShellRuntime>,
    kind: &'static str,
    live: Lookup<M>,
    operation: &'static str,
    invoke: Edit<M>,
) -> JsResult<()> {
    let read = runtime.clone();
    globals.set(
        format!("__{kind}_value"),
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<String> {
                let state = live(&ctx, &read, handle)?;
                scope::with_current_app(|cx| state.read(cx).value().to_string())
                    .ok_or_else(|| needs_call(&ctx, "value()"))
            },
        ),
    )?;
    let write = runtime.clone();
    globals.set(
        format!("__{kind}_set_value"),
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle, value: String| -> JsResult<()> {
                let state = live(&ctx, &write, handle)?;
                scope::with_current(|window, cx| {
                    state.update(cx, |state, cx| state.set_value(value, window, cx));
                })
                .ok_or_else(|| needs_call(&ctx, "set_value()"))
            },
        ),
    )?;
    for (method, focus) in [("focus", true), ("blur", false)] {
        let runtime = runtime.clone();
        globals.set(
            format!("__{kind}_{method}"),
            Func::from(move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<()> {
                let state = live(&ctx, &runtime, handle)?;
                scope::with_current(|window, cx| {
                    state.update(cx, |state, cx| {
                        if focus {
                            state.focus(window, cx)
                        } else {
                            state.blur(window, cx)
                        }
                    });
                })
                .ok_or_else(|| needs_call(&ctx, if focus { "focus()" } else { "blur()" }))
            }),
        )?;
    }
    let runtime = runtime.clone();
    globals.set(
        operation,
        Func::from(
            move |ctx: Ctx<'_>,
                  handle: EntityHandle,
                  method: String,
                  args: PlainDataArguments|
                  -> JsResult<DataResult> {
                if !matches!(
                    method.as_str(),
                    "value" | "content" | "tokens" | "selected_range"
                ) {
                    refuse_mutation_in_render(&ctx, &method)?;
                }
                let state = live(&ctx, &runtime, handle)?;
                scope::with_current(|window, cx| invoke(&state, &method, &args.0, window, cx))
                    .ok_or_else(|| {
                        Exception::throw_type(&ctx, "text operation requires a live host call")
                    })?
                    .map(DataResult)
                    .map_err(|error| state_operation_error(&ctx, error))
            },
        ),
    )
}
