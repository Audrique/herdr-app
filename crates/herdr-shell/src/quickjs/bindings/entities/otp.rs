use crate::quickjs::ShellRuntime;
use crate::runtime::entities::{EntityHandle, EntityStore};
use crate::runtime::scope::{self, ScopePhase};
use crate::view::spec::Component;
use rquickjs::{Ctx, Exception, Object, Result as JsResult, function::Func};
use std::rc::Weak;

use super::{element, entity_limit_reached, needs_call, refuse_creation_in_render, upgrade};

pub(super) fn install(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    let create_otp = runtime.clone();
    globals.set(
        "__otp_state_new",
        Func::from(
            move |ctx: Ctx<'_>,
                  length: f64,
                  value: Option<String>,
                  masked: bool|
                  -> JsResult<EntityHandle> {
                refuse_creation_in_render(&ctx, "OtpState.new(...)")?;

                // The prelude refuses the same range at the call site; this is
                // the backstop that keeps a host bug from laying out a hundred
                // thousand cells.
                if !(length.is_finite() && length.fract() == 0.0 && (1.0..=64.0).contains(&length))
                {
                    return Err(Exception::throw_type(
                        &ctx,
                        "OtpState.new(length) expects a whole number between 1 and 64",
                    ));
                }

                let store = upgrade(&create_otp, &ctx)?;
                scope::with_current(|window, cx| {
                    store
                        .entities()
                        .create_otp(
                            length as usize,
                            value,
                            masked,
                            scope::current_application_generation(),
                            window,
                            cx,
                        )
                        .map_err(|_| entity_limit_reached(&ctx))
                })
                .ok_or_else(|| {
                    Exception::throw_type(
                        &ctx,
                        "OtpState.new(...) needs a live host call; call it from init() \
                         or an event handler",
                    )
                })?
            },
        ),
    )?;

    let read_otp = runtime.clone();
    globals.set(
        "__otp_value",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<String> {
                let state = live_otp(&ctx, &read_otp, handle)?;
                scope::with_current_app(|cx| state.read(cx).value().to_string())
                    .ok_or_else(|| needs_call(&ctx, "value()"))
            },
        ),
    )?;

    let write_otp = runtime.clone();
    globals.set(
        "__otp_set_value",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle, value: String| -> JsResult<()> {
                let state = live_otp(&ctx, &write_otp, handle)?;
                // Deliberately unvalidated, as base is: only keystrokes are
                // digits-only, and base's legacy contract lets a caller display
                // an arbitrary value. Anything past the length is stored and
                // never drawn.
                scope::with_current(|window, cx| {
                    state.update(cx, |state, cx| state.set_value(value, window, cx));
                    refresh_current_view(cx);
                })
                .ok_or_else(|| needs_call(&ctx, "set_value()"))
            },
        ),
    )?;

    let length_otp = runtime.clone();
    globals.set(
        "__otp_len",
        Func::from(move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<f64> {
            let state = live_otp(&ctx, &length_otp, handle)?;
            scope::with_current_app(|cx| state.read(cx).len() as f64)
                .ok_or_else(|| needs_call(&ctx, "len()"))
        }),
    )?;

    let masked_otp = runtime.clone();
    globals.set(
        "__otp_is_masked",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<bool> {
                let state = live_otp(&ctx, &masked_otp, handle)?;
                scope::with_current_app(|cx| state.read(cx).is_masked())
                    .ok_or_else(|| needs_call(&ctx, "is_masked()"))
            },
        ),
    )?;

    let mask_otp = runtime.clone();
    globals.set(
        "__otp_set_masked",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle, masked: bool| -> JsResult<()> {
                let state = live_otp(&ctx, &mask_otp, handle)?;
                scope::with_current(|window, cx| {
                    state.update(cx, |state, cx| state.set_masked(masked, window, cx));
                    refresh_current_view(cx);
                })
                .ok_or_else(|| needs_call(&ctx, "set_masked()"))
            },
        ),
    )?;

    let focus_otp = runtime.clone();
    globals.set(
        "__otp_focus",
        Func::from(move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<()> {
            let state = live_otp(&ctx, &focus_otp, handle)?;
            scope::with_current(|window, cx| {
                state.update(cx, |state, cx| state.focus(window, cx));
            })
            .ok_or_else(|| needs_call(&ctx, "focus()"))
        }),
    )?;

    element(
        globals,
        runtime,
        "__otp_element",
        "OTP",
        EntityStore::otp,
        Component::OtpInput,
    )?;
    Ok(())
}

fn live_otp(
    ctx: &Ctx<'_>,
    runtime: &Weak<ShellRuntime>,
    handle: EntityHandle,
) -> JsResult<gpui::Entity<gpui_base::OtpState>> {
    upgrade(runtime, ctx)?
        .entities()
        .otp(handle)
        .ok_or_else(|| Exception::throw_type(ctx, "this OTP state has been released"))
}

/// Refreshes script-derived presentation after a controlled retained-state
/// mutation. During render/layout mutation is outside the notify contract, and
/// trying to re-enter the view being rendered would panic.
fn refresh_current_view(cx: &mut gpui::App) {
    if !scope::current_phase().is_some_and(ScopePhase::allows_notify) {
        return;
    }
    if let Some(view) = scope::current_view() {
        view.update(cx, |view, cx| view.refresh(cx));
    }
}
