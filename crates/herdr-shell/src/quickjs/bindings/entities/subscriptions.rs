use crate::quickjs::ShellRuntime;
use crate::quickjs::execution::callback::SubscriptionHandler;
use crate::runtime::entities::{EntityHandle, InputEventName, OtpEventName, SliderEventName};
use crate::runtime::scope;
use rquickjs::{
    Ctx, Exception, FromJs, Function, Object, Persistent, Result as JsResult, Value, function::Func,
};
use std::rc::Weak;

use super::upgrade;

// Persist inside FromJs, where the JS context and function have the same lifetime.
struct Handler(Persistent<Function<'static>>);

impl<'js> FromJs<'js> for Handler {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let function = value
            .as_function()
            .ok_or_else(|| Exception::throw_type(ctx, "expected a function"))?;
        Ok(Self(Persistent::save(ctx, function.clone())))
    }
}

enum Event {
    Text(InputEventName),
    Slider(SliderEventName),
    Otp(OtpEventName),
    Calendar,
    Dock,
}

impl Event {
    fn input(ctx: &Ctx<'_>, name: &str) -> JsResult<Self> {
        InputEventName::from_name(name)
            .map(Self::Text)
            .ok_or_else(|| unknown(ctx, "input", name, InputEventName::NAMES))
    }

    fn slider(ctx: &Ctx<'_>, name: &str) -> JsResult<Self> {
        SliderEventName::from_name(name)
            .map(Self::Slider)
            .ok_or_else(|| unknown(ctx, "slider", name, SliderEventName::NAMES))
    }

    fn otp(ctx: &Ctx<'_>, name: &str) -> JsResult<Self> {
        OtpEventName::from_name(name)
            .map(Self::Otp)
            .ok_or_else(|| unknown(ctx, "OTP", name, OtpEventName::NAMES))
    }

    fn calendar(ctx: &Ctx<'_>, name: &str) -> JsResult<Self> {
        if name == "change" {
            Ok(Self::Calendar)
        } else {
            Err(unknown(ctx, "calendar", name, &["change"]))
        }
    }

    fn dock(ctx: &Ctx<'_>, name: &str) -> JsResult<Self> {
        if name == "layout_changed" {
            Ok(Self::Dock)
        } else {
            Err(unknown(ctx, "dock", name, &["layout_changed"]))
        }
    }

    fn subscribe(
        self,
        ctx: &Ctx<'_>,
        runtime: &Weak<ShellRuntime>,
        handle: EntityHandle,
        kind: &str,
        callback: Handler,
    ) -> JsResult<bool> {
        // A subscription owns a generation-scoped callback. Capturing the
        // runtime strongly here would keep its own entity store alive.
        let saved = SubscriptionHandler::capture(callback.0);
        let dispatch = runtime.clone();
        let store = upgrade(runtime, ctx)?;
        let subscribed = scope::with_current(|window, cx| {
            let mut entities = store.entities();
            match self {
                Self::Text(event) => {
                    entities.subscribe_input(handle, event, window, cx, move |event, window, cx| {
                        if let Some(runtime) = dispatch.upgrade() {
                            runtime.dispatch_input_event(&saved, event, window, cx);
                        }
                    })
                }
                Self::Slider(event) => entities.subscribe_slider(
                    handle,
                    event,
                    window,
                    cx,
                    move |value, window, cx| {
                        if let Some(runtime) = dispatch.upgrade() {
                            runtime.dispatch_slider_event(&saved, value, window, cx);
                        }
                    },
                ),
                Self::Otp(event) => {
                    entities.subscribe_otp(handle, event, window, cx, move |event, window, cx| {
                        if let Some(runtime) = dispatch.upgrade() {
                            runtime.dispatch_otp_event(&saved, event, window, cx);
                        }
                    })
                }
                Self::Dock => {
                    entities.subscribe_dock(handle, window, cx, move |event, window, cx| {
                        if matches!(event, gpui_base::dock::DockEvent::LayoutChanged)
                            && let Some(runtime) = dispatch.upgrade()
                        {
                            runtime.dispatch_dock_event(&saved, window, cx);
                        }
                    })
                }
                Self::Calendar => {
                    entities.subscribe_calendar(handle, window, cx, move |event, window, cx| {
                        let gpui_base::CalendarEvent::Selected(date) = event;
                        if let Some(runtime) = dispatch.upgrade() {
                            runtime.dispatch_calendar_event(
                                &saved,
                                super::calendar::date_to_parts(*date),
                                window,
                                cx,
                            );
                        }
                    })
                }
            }
        })
        .ok_or_else(|| {
            Exception::throw_type(
                ctx,
                "on(...) needs a live host call; subscribe from init() or an event handler",
            )
        })?;
        if !subscribed {
            return Err(Exception::throw_type(
                ctx,
                &format!("this {kind} state has been released"),
            ));
        }
        Ok(true)
    }
}

fn unknown(ctx: &Ctx<'_>, kind: &str, name: &str, valid: &[&str]) -> rquickjs::Error {
    Exception::throw_type(
        ctx,
        &format!(
            "unknown {kind} event `{name}`; expected one of: {}",
            valid.join(", ")
        ),
    )
}

type Parse = fn(&Ctx<'_>, &str) -> JsResult<Event>;

pub(super) fn install(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    for (binding, kind, parse) in [
        ("__input_on", "input", Event::input as Parse),
        ("__textarea_on", "textarea", Event::input),
        ("__editor_on", "editor", Event::input),
        ("__slider_on", "slider", Event::slider),
        ("__otp_on", "OTP", Event::otp),
        ("__calendar_on", "calendar", Event::calendar),
        ("__dock_on", "dock area", Event::dock),
    ] {
        let runtime = runtime.clone();
        globals.set(
            binding,
            Func::from(
                move |ctx: Ctx<'_>,
                      handle: EntityHandle,
                      name: String,
                      handler: Handler|
                      -> JsResult<bool> {
                    parse(&ctx, &name)?.subscribe(&ctx, &runtime, handle, kind, handler)
                },
            ),
        )?;
    }
    Ok(())
}
