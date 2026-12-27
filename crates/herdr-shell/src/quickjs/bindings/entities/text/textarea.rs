use crate::quickjs::ShellRuntime;
use crate::runtime::entities::{EntityHandle, EntityStore};
use crate::runtime::scope;
use crate::view::spec::Component;
use rquickjs::{Ctx, Exception, Object, Result as JsResult, function::Func};
use std::rc::Weak;

use super::super::{element, entity_limit_reached, needs_call, refuse_creation_in_render, upgrade};

pub(super) fn install(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    super::bind(
        globals,
        runtime,
        "textarea",
        live_textarea,
        "__textarea_token_call",
        crate::components::input_tokens::invoke_textarea,
    )?;
    element(
        globals,
        runtime,
        "__textarea_element",
        "textarea",
        EntityStore::textarea,
        Component::Textarea,
    )?;
    let create_textarea = runtime.clone();
    globals.set(
        "__textarea_state_new",
        Func::from(
            move |ctx: Ctx<'_>,
                  placeholder: Option<String>,
                  value: Option<String>,
                  rows: Option<usize>|
                  -> JsResult<EntityHandle> {
                refuse_creation_in_render(&ctx, "TextareaState.new(...)")?;

                let store = upgrade(&create_textarea, &ctx)?;
                scope::with_current(|window, cx| {
                    store
                        .entities()
                        .create_textarea(
                            placeholder,
                            value,
                            rows,
                            scope::current_application_generation(),
                            window,
                            cx,
                        )
                        .map_err(|_| entity_limit_reached(&ctx))
                })
                .ok_or_else(|| {
                    Exception::throw_type(
                        &ctx,
                        "TextareaState.new(...) needs a live host call; call it from init() \
                         or an event handler",
                    )
                })?
            },
        ),
    )?;

    let rows_runtime = runtime.clone();
    globals.set(
        "__textarea_set_rows",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle, rows: usize| -> JsResult<()> {
                let state = live_textarea(&ctx, &rows_runtime, handle)?;
                scope::with_current_app(|cx| {
                    state.update(cx, |state, cx| state.set_rows(rows, cx));
                })
                .ok_or_else(|| needs_call(&ctx, "set_rows()"))
            },
        ),
    )?;

    let grow_runtime = runtime.clone();
    globals.set(
        "__textarea_set_auto_grow",
        Func::from(
            move |ctx: Ctx<'_>,
                  handle: EntityHandle,
                  min_rows: usize,
                  max_rows: usize|
                  -> JsResult<()> {
                let state = live_textarea(&ctx, &grow_runtime, handle)?;
                scope::with_current_app(|cx| {
                    state.update(cx, |state, cx| state.set_auto_grow(min_rows, max_rows, cx));
                })
                .ok_or_else(|| needs_call(&ctx, "set_auto_grow()"))
            },
        ),
    )?;

    let wrap_runtime = runtime.clone();
    globals.set(
        "__textarea_set_soft_wrap",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle, wrap: bool| -> JsResult<()> {
                let state = live_textarea(&ctx, &wrap_runtime, handle)?;
                // Needs the window as well as the app: turning wrapping on
                // re-measures against the width the last layout produced.
                scope::with_current(|window, cx| {
                    state.update(cx, |state, cx| state.set_soft_wrap(wrap, window, cx));
                })
                .ok_or_else(|| needs_call(&ctx, "set_soft_wrap()"))
            },
        ),
    )?;

    Ok(())
}

fn live_textarea(
    ctx: &Ctx<'_>,
    runtime: &Weak<ShellRuntime>,
    handle: EntityHandle,
) -> JsResult<gpui::Entity<gpui_base::input::TextareaState>> {
    upgrade(runtime, ctx)?
        .entities()
        .textarea(handle)
        .ok_or_else(|| Exception::throw_type(ctx, "this textarea state has been released"))
}
