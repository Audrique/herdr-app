use crate::quickjs::ShellRuntime;
use crate::runtime::entities::{EntityHandle, EntityStore};
use crate::runtime::scope;
use crate::view::spec::Component;
use gpui_base::NumberStep;
use rquickjs::{Ctx, Exception, Object, Result as JsResult, function::Func};
use std::rc::Weak;

use super::super::{element, entity_limit_reached, needs_call, refuse_creation_in_render, upgrade};

pub(super) fn install(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    super::bind(
        globals,
        runtime,
        "input",
        live,
        "__input_token_call",
        crate::components::input_tokens::invoke_input,
    )?;
    element(
        globals,
        runtime,
        "__input_element",
        "input",
        EntityStore::input,
        Component::Input,
    )?;
    let create = runtime.clone();
    globals.set(
        "__input_state_new",
        Func::from(
            move |ctx: Ctx<'_>,
                  placeholder: Option<String>,
                  value: Option<String>|
                  -> JsResult<EntityHandle> {
                refuse_creation_in_render(&ctx, "InputState.new(...)")?;

                let store = upgrade(&create, &ctx)?;
                scope::with_current(|window, cx| {
                    store
                        .entities()
                        .create_input(
                            placeholder,
                            value,
                            scope::current_application_generation(),
                            window,
                            cx,
                        )
                        .map_err(|_| entity_limit_reached(&ctx))
                })
                .ok_or_else(|| {
                    Exception::throw_type(
                        &ctx,
                        "InputState.new(...) needs a live host call; call it from init() \
                         or an event handler",
                    )
                })?
            },
        ),
    )?;

    let step_runtime = runtime.clone();
    globals.set(
        "__input_set_step",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle, step: Option<f64>| -> JsResult<()> {
                let state = live(&ctx, &step_runtime, handle)?;
                scope::with_current(|window, cx| {
                    state.update(cx, |state, cx| {
                        state.set_step(step.map(NumberStep::from), window, cx)
                    });
                })
                .ok_or_else(|| needs_call(&ctx, "set_step()"))
            },
        ),
    )?;

    let min_runtime = runtime.clone();
    globals.set(
        "__input_set_min",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle, min: Option<f64>| -> JsResult<()> {
                let state = live(&ctx, &min_runtime, handle)?;
                scope::with_current(|window, cx| {
                    state.update(cx, |state, cx| state.set_min(min, window, cx));
                })
                .ok_or_else(|| needs_call(&ctx, "set_min()"))
            },
        ),
    )?;

    let max_runtime = runtime.clone();
    globals.set(
        "__input_set_max",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle, max: Option<f64>| -> JsResult<()> {
                let state = live(&ctx, &max_runtime, handle)?;
                scope::with_current(|window, cx| {
                    state.update(cx, |state, cx| state.set_max(max, window, cx));
                })
                .ok_or_else(|| needs_call(&ctx, "set_max()"))
            },
        ),
    )?;

    let masked_runtime = runtime.clone();
    globals.set(
        "__input_set_masked",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle, masked: bool| -> JsResult<()> {
                let state = live(&ctx, &masked_runtime, handle)?;
                scope::with_current(|window, cx| {
                    state.update(cx, |state, cx| state.set_masked(masked, window, cx));
                })
                .ok_or_else(|| needs_call(&ctx, "set_masked()"))
            },
        ),
    )?;

    let loading_runtime = runtime.clone();
    globals.set(
        "__input_set_loading",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle, loading: bool| -> JsResult<()> {
                let state = live(&ctx, &loading_runtime, handle)?;
                scope::with_current(|window, cx| {
                    state.update(cx, |state, cx| state.set_loading(loading, window, cx));
                })
                .ok_or_else(|| needs_call(&ctx, "set_loading()"))
            },
        ),
    )?;

    element(
        globals,
        runtime,
        "__number_input_element",
        "input",
        EntityStore::input,
        Component::NumberInput,
    )?;
    Ok(())
}

fn live(
    ctx: &Ctx<'_>,
    runtime: &Weak<ShellRuntime>,
    handle: EntityHandle,
) -> JsResult<gpui::Entity<gpui_base::input::InputState>> {
    upgrade(runtime, ctx)?
        .entities()
        .input(handle)
        .ok_or_else(|| Exception::throw_type(ctx, "this input state has been released"))
}
