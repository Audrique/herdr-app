use crate::quickjs::ShellRuntime;
use crate::runtime::entities::EntityHandle;
use crate::runtime::scope::{self, ScopePhase};
use rquickjs::{Ctx, Exception, Object, Result as JsResult, function::Func};
use std::rc::Weak;

use super::{entity_limit_reached, needs_call, refuse_mutation_in_render, upgrade};

pub(super) fn install(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    let create_focus = runtime.clone();
    globals.set(
        "__focus_handle_new",
        Func::from(move |ctx: Ctx<'_>| -> JsResult<EntityHandle> {
            let phase = scope::current_phase();
            if matches!(phase, Some(ScopePhase::Render) | Some(ScopePhase::Layout)) {
                return Err(Exception::throw_type(
                    &ctx,
                    "cx.focus_handle() cannot run during render; a handle created there would \
                     be a new one every frame, so the focus it tracks would be dropped by the \
                     next repaint. Create it in init() or in an event handler and keep it on \
                     the view",
                ));
            }

            let store = upgrade(&create_focus, &ctx)?;
            scope::with_current_app(|cx| {
                store
                    .entities()
                    .create_focus(scope::current_application_generation(), cx)
                    .map_err(|_| entity_limit_reached(&ctx))
            })
            .ok_or_else(|| {
                Exception::throw_type(
                    &ctx,
                    "cx.focus_handle() needs a live host call; call it from init() or an \
                     event handler",
                )
            })?
        }),
    )?;

    let take_focus = runtime.clone();
    globals.set(
        "__focus_focus",
        Func::from(move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<()> {
            refuse_mutation_in_render(&ctx, "FocusHandle.focus()")?;
            let focus = live_focus(&ctx, &take_focus, handle)?;
            scope::with_current(|window, cx| window.focus(&focus, cx))
                .ok_or_else(|| needs_call(&ctx, "focus()"))
        }),
    )?;

    let read_focus = runtime.clone();
    globals.set(
        "__focus_is_focused",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<bool> {
                let focus = live_focus(&ctx, &read_focus, handle)?;
                // Through the window rather than the handle alone: focus is a
                // fact about one window, and `is_focused` needs it to answer.
                scope::with_current(|window, _| focus.is_focused(window))
                    .ok_or_else(|| needs_call(&ctx, "is_focused()"))
            },
        ),
    )?;

    Ok(())
}

fn live_focus(
    ctx: &Ctx<'_>,
    runtime: &Weak<ShellRuntime>,
    handle: EntityHandle,
) -> JsResult<gpui::FocusHandle> {
    upgrade(runtime, ctx)?
        .entities()
        .focus(handle)
        .ok_or_else(|| Exception::throw_type(ctx, "this focus handle has been released"))
}
