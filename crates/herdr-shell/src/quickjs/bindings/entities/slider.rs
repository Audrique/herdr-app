use crate::quickjs::ShellRuntime;
use crate::quickjs::execution::values::ArrayArg;
use crate::runtime::entities::{EntityHandle, EntityStore};
use crate::runtime::scope;
use crate::view::spec::Component;
use gpui_base::slider::{SliderScale, SliderState, SliderValue};
use rquickjs::{Ctx, Exception, Object, Result as JsResult, function::Func};
use std::rc::Weak;

use super::{element, entity_limit_reached, needs_call, refuse_creation_in_render, upgrade};

pub(super) fn install(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    let create_slider = runtime.clone();
    globals.set(
        "__slider_state_new",
        Func::from(
            move |ctx: Ctx<'_>,
                  min: f64,
                  max: f64,
                  step: f64,
                  scale: String,
                  ArrayArg(value): ArrayArg<f64>|
                  -> JsResult<EntityHandle> {
                refuse_creation_in_render(&ctx, "SliderState.new(...)")?;

                let scale = match scale.as_str() {
                    "linear" => SliderScale::Linear,
                    "logarithmic" => SliderScale::Logarithmic,
                    _ => {
                        return Err(Exception::throw_type(
                            &ctx,
                            "SliderState.new scale must be \"linear\" or \"logarithmic\"",
                        ));
                    }
                };
                let value =
                    slider_value(&ctx, &value, "SliderState.new value")?.ok_or_else(|| {
                        Exception::throw_type(
                            &ctx,
                            "SliderState.new value must be a number, or a pair [start, end]",
                        )
                    })?;
                // Invalid bounds panic in GPUI. Validate the converted f32s before setting the scale.
                let min = native_slider_number(&ctx, min, "SliderState.new min")?;
                let max = native_slider_number(&ctx, max, "SliderState.new max")?;
                let step = native_slider_number(&ctx, step, "SliderState.new step")?;
                let sane = min.is_finite()
                    && max.is_finite()
                    && step.is_finite()
                    && max > min
                    && step > 0.0
                    && (scale.is_linear() || min > 0.0);
                if !sane {
                    return Err(Exception::throw_type(
                        &ctx,
                        "SliderState.new needs a finite min below its max and a positive step, \
                         and a logarithmic scale needs a min above zero",
                    ));
                }

                let store = upgrade(&create_slider, &ctx)?;
                scope::with_current_app(|cx| {
                    let slider = SliderState::new()
                        .min(min)
                        .max(max)
                        .step(step)
                        .scale(scale)
                        .default_value(value);
                    store
                        .entities()
                        .create_slider(slider, scope::current_application_generation(), cx)
                        .map_err(|_| entity_limit_reached(&ctx))
                })
                .ok_or_else(|| {
                    Exception::throw_type(
                        &ctx,
                        "SliderState.new(...) needs a live host call; call it from init() \
                         or an event handler",
                    )
                })?
            },
        ),
    )?;

    let read_slider = runtime.clone();
    globals.set(
        "__slider_value",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<Vec<f64>> {
                let state = live_slider(&ctx, &read_slider, handle)?;
                scope::with_current_app(|cx| match state.read(cx).value() {
                    SliderValue::Single(value) => vec![f64::from(value)],
                    SliderValue::Range(start, end) => vec![f64::from(start), f64::from(end)],
                })
                .ok_or_else(|| needs_call(&ctx, "value()"))
            },
        ),
    )?;

    let write_slider = runtime.clone();
    globals.set(
        "__slider_set_value",
        Func::from(
            move |ctx: Ctx<'_>,
                  handle: EntityHandle,
                  ArrayArg(value): ArrayArg<f64>|
                  -> JsResult<()> {
                let state = live_slider(&ctx, &write_slider, handle)?;
                let value = slider_value(&ctx, &value, "set_value(value)")?.ok_or_else(|| {
                    Exception::throw_type(
                        &ctx,
                        "set_value(value) expects a number, or a pair [start, end]",
                    )
                })?;
                // Needs the window as well as the app, because base's own
                // setter does: it takes one so a control that has to re-measure
                // on a new value can.
                scope::with_current(|window, cx| {
                    state.update(cx, |state, cx| state.set_value(value, window, cx));
                })
                .ok_or_else(|| needs_call(&ctx, "set_value()"))
            },
        ),
    )?;

    // One call for all three, because they are read together — a label saying
    // "40 of 100, in steps of 5" is three questions with one answer.
    let bounds_slider = runtime.clone();
    globals.set(
        "__slider_bounds",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<Vec<f64>> {
                let state = live_slider(&ctx, &bounds_slider, handle)?;
                scope::with_current_app(|cx| {
                    let state = state.read(cx);
                    vec![
                        f64::from(state.min_value()),
                        f64::from(state.max_value()),
                        f64::from(state.step_value()),
                    ]
                })
                .ok_or_else(|| needs_call(&ctx, "min_value()"))
            },
        ),
    )?;

    for (name, build) in [
        (
            "__slider_element",
            Component::Slider as fn(EntityHandle) -> Component,
        ),
        ("__slider_track_element", Component::SliderTrack),
        ("__slider_indicator_element", Component::SliderIndicator),
        ("__slider_thumb_element", Component::SliderThumb),
    ] {
        element(globals, runtime, name, "slider", EntityStore::slider, build)?;
    }
    Ok(())
}

fn live_slider(
    ctx: &Ctx<'_>,
    runtime: &Weak<ShellRuntime>,
    handle: EntityHandle,
) -> JsResult<gpui::Entity<gpui_base::slider::SliderState>> {
    upgrade(runtime, ctx)?
        .entities()
        .slider(handle)
        .ok_or_else(|| Exception::throw_type(ctx, "this slider state has been released"))
}

/// One number is one thumb; two are the ends of a range.
///
/// The pair crosses as an array in both directions because a bare number
/// cannot say which of the two the script meant, and a range slider told to
/// take a single value would silently become a single-value one.
fn slider_value(ctx: &Ctx<'_>, values: &[f64], api: &str) -> JsResult<Option<SliderValue>> {
    match values {
        [single] => Ok(Some(SliderValue::Single(native_slider_number(
            ctx, *single, api,
        )?))),
        [start, end] => Ok(Some(SliderValue::Range(
            native_slider_number(ctx, *start, api)?,
            native_slider_number(ctx, *end, api)?,
        ))),
        _ => Ok(None),
    }
}

fn native_slider_number(ctx: &Ctx<'_>, value: f64, name: &str) -> JsResult<f32> {
    let narrowed = value as f32;
    if !narrowed.is_finite() {
        return Err(Exception::throw_range(
            ctx,
            &format!("{name} does not fit the native slider number range"),
        ));
    }
    Ok(narrowed)
}
