//! GPUI supplies calendar state and grid data. The mod draws each day.
//! Value shape distinguishes a single date from a partially selected range.

use crate::quickjs::ShellRuntime;
use crate::quickjs::execution::values::ArrayArg;
use crate::runtime::entities::EntityHandle;
use crate::runtime::scope;
use rquickjs::{Ctx, Exception, Object, Result as JsResult, function::Func};
use std::rc::Weak;

use super::{alive, entity_limit_reached, needs_call, refuse_creation_in_render};

pub(super) fn install(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    let create_calendar = runtime.clone();
    globals.set(
        "__calendar_state_new",
        Func::from(move |ctx: Ctx<'_>| -> JsResult<EntityHandle> {
            refuse_creation_in_render(&ctx, "CalendarState.new()")?;
            let store = alive(&ctx, &create_calendar)?;
            scope::with_current(|window, cx| {
                store
                    .entities()
                    .create_calendar(scope::current_application_generation(), window, cx)
                    .map_err(|_| entity_limit_reached(&ctx))
            })
            .ok_or_else(|| {
                Exception::throw_type(
                    &ctx,
                    "CalendarState.new() needs a live host call; call it from init() or an \
                     event handler",
                )
            })?
        }),
    )?;

    let calendar_days = runtime.clone();
    globals.set(
        "__calendar_month_days",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<Vec<Vec<Vec<String>>>> {
                let state = calendar_state(&ctx, &calendar_days, handle)?;
                scope::with_current_app(|cx| {
                    state
                        .read(cx)
                        .month_days()
                        .into_iter()
                        .map(|weeks| {
                            weeks
                                .into_iter()
                                .map(|days| days.into_iter().map(format_civil_date).collect())
                                .collect()
                        })
                        .collect()
                })
                .ok_or_else(|| needs_call(&ctx, "month_days()"))
            },
        ),
    )?;

    let calendar_year = runtime.clone();
    globals.set(
        "__calendar_year",
        Func::from(move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<i32> {
            let state = calendar_state(&ctx, &calendar_year, handle)?;
            scope::with_current_app(|cx| state.read(cx).current_year())
                .ok_or_else(|| needs_call(&ctx, "year()"))
        }),
    )?;

    let calendar_month = runtime.clone();
    globals.set(
        "__calendar_month",
        Func::from(move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<u32> {
            let state = calendar_state(&ctx, &calendar_month, handle)?;
            scope::with_current_app(|cx| u32::from(state.read(cx).current_month()))
                .ok_or_else(|| needs_call(&ctx, "month()"))
        }),
    )?;

    let calendar_today = runtime.clone();
    globals.set(
        "__calendar_today",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<String> {
                let state = calendar_state(&ctx, &calendar_today, handle)?;
                scope::with_current_app(|cx| state.read(cx).today().to_string())
                    .ok_or_else(|| needs_call(&ctx, "today()"))
            },
        ),
    )?;

    let calendar_value = runtime.clone();
    globals.set(
        "__calendar_value",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<Vec<Option<String>>> {
                let state = calendar_state(&ctx, &calendar_value, handle)?;
                scope::with_current_app(|cx| date_to_parts(state.read(cx).date()))
                    .ok_or_else(|| needs_call(&ctx, "value()"))
            },
        ),
    )?;

    let calendar_set_value = runtime.clone();
    globals.set(
        "__calendar_set_value",
        Func::from(
            move |ctx: Ctx<'_>,
                  handle: EntityHandle,
                  ArrayArg(parts): ArrayArg<Option<String>>|
                  -> JsResult<()> {
                let state = calendar_state(&ctx, &calendar_set_value, handle)?;
                let date = date_from_parts(&ctx, &parts)?;
                scope::with_current(|window, cx| {
                    state.update(cx, |state, cx| state.set_date(date, window, cx));
                })
                .ok_or_else(|| needs_call(&ctx, "set_value()"))
            },
        ),
    )?;

    // Moving the month is a mutation, so it is refused during a render pass for
    // the reason every other one is: a frame that moved the month it was
    // drawing would draw one month and describe another.
    for (name, forward) in [
        ("__calendar_next_month", true),
        ("__calendar_prev_month", false),
    ] {
        let runtime = runtime.clone();
        globals.set(
            name,
            Func::from(move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<()> {
                let api = if forward {
                    "next_month()"
                } else {
                    "prev_month()"
                };
                refuse_creation_in_render(&ctx, api)?;
                let state = calendar_state(&ctx, &runtime, handle)?;
                scope::with_current_app(|cx| {
                    state.update(cx, |state, cx| {
                        if forward {
                            state.next_month();
                        } else {
                            state.prev_month();
                        }
                        cx.notify();
                    });
                })
                .ok_or_else(|| needs_call(&ctx, api))
            }),
        )?;
    }

    Ok(())
}

fn calendar_state(
    ctx: &Ctx<'_>,
    runtime: &Weak<ShellRuntime>,
    handle: EntityHandle,
) -> JsResult<gpui::Entity<gpui_base::CalendarState>> {
    alive(ctx, runtime)?
        .entities()
        .calendar(handle)
        .ok_or_else(|| {
            Exception::throw_type(
                ctx,
                "this calendar state has been released; a handle cannot be used after release()",
            )
        })
}

/// Explicit calendar wire format matching Chrono's `NaiveDate::to_string()`:
/// `YYYY-MM-DD` for non-negative years and `-YYYY-MM-DD` for negative years,
/// so every date round-trips cleanly through `jiff::civil::Date::strptime("%Y-%m-%d", ...)`.
fn format_civil_date(day: jiff::civil::Date) -> String {
    let year = day.year();
    if year < 0 {
        format!(
            "-{:04}-{:02}-{:02}",
            year.unsigned_abs(),
            day.month(),
            day.day()
        )
    } else {
        format!("{:04}-{:02}-{:02}", year, day.month(), day.day())
    }
}

/// One slot means a single date. Two slots mean a range, even before
/// the second date is chosen. Value reads and events use the same encoding.
pub(in crate::quickjs) fn date_to_parts(date: gpui_base::Date) -> Vec<Option<String>> {
    match date {
        gpui_base::Date::Single(day) => vec![day.map(format_civil_date)],
        gpui_base::Date::Range(start, end) => {
            vec![start.map(format_civil_date), end.map(format_civil_date)]
        }
    }
}

/// The same slots, read back. Two of them means a range was meant.
fn date_from_parts(ctx: &Ctx<'_>, parts: &[Option<String>]) -> JsResult<gpui_base::Date> {
    let day = |slot: Option<&String>| -> JsResult<Option<jiff::civil::Date>> {
        let Some(text) = slot else {
            return Ok(None);
        };
        jiff::civil::Date::strptime("%Y-%m-%d", text)
            .map(Some)
            .map_err(|error| {
                Exception::throw_type(
                    ctx,
                    &format!("`{text}` is not a date in the form \"YYYY-MM-DD\": {error}"),
                )
            })
    };
    match parts {
        [single] => Ok(gpui_base::Date::Single(day(single.as_ref())?)),
        [start, end] => Ok(gpui_base::Date::Range(
            day(start.as_ref())?,
            day(end.as_ref())?,
        )),
        _ => Err(Exception::throw_type(
            ctx,
            "a calendar date is null, \"YYYY-MM-DD\", or a two-element array of those",
        )),
    }
}
