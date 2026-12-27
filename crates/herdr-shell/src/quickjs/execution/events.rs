//! Translate GPUI events into arguments for the script handler.
use super::{callback::SubscriptionHandler, context::script_keystroke};
use crate::{
    host::modules::HostValue,
    quickjs::{ButtonEvent, ShellRuntime, bindings::entities},
    view::spec::CallbackId,
};
use gpui::{App, ClickEvent, Window};
use rquickjs::{Ctx, Object, Result as JsResult};
use std::rc::Rc;

impl ShellRuntime {
    /// Dock subscriptions read the layout through dump(). Only cx is delivered.
    pub(in crate::quickjs) fn dispatch_dock_event(
        self: &Rc<Self>,
        subscription: &SubscriptionHandler,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_subscription(
            subscription,
            "dock layout",
            window,
            cx,
            |_, handler, context| handler.call::<_, ()>((context,)),
        );
    }

    pub(crate) fn dispatch_item_key(
        self: &Rc<Self>,
        id: CallbackId,
        key: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_event(id, "item click", window, cx, |_, handler, context| {
            handler.call::<_, ()>((key, context))
        });
    }

    /// Row handlers receive the key before the ordinary row-relative button payload.
    pub(crate) fn dispatch_item_mouse_button(
        self: &Rc<Self>,
        id: CallbackId,
        key: &str,
        event: ButtonEvent,
        bounds: Option<gpui::Bounds<gpui::Pixels>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_event(id, "item press", window, cx, |ctx, handler, context| {
            let event = mouse_button_payload(ctx, event, bounds)?;
            handler.call::<_, ()>((key, event, context))
        });
    }

    pub(in crate::quickjs) fn dispatch_otp_event(
        self: &Rc<Self>,
        subscription: &SubscriptionHandler,
        _event: &gpui_base::OtpEvent,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_subscription(subscription, "OTP", window, cx, |ctx, handler, context| {
            let payload = Object::new(ctx.clone())?;
            handler.call::<_, ()>((payload, context))
        });
    }

    pub(crate) fn dispatch_click(
        self: &Rc<Self>,
        id: CallbackId,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_event(id, "click", window, cx, |ctx, handler, context| {
            let click_count = event.click_count();
            let modifiers = event.modifiers();
            let payload = Object::new(ctx.clone())?;
            payload.set("click_count", click_count)?;

            payload.set("modifiers", modifiers_object(ctx, modifiers)?)?;

            handler.call::<_, ()>((payload, context))
        });
    }

    pub(in crate::quickjs) fn dispatch_input_event(
        self: &Rc<Self>,
        subscription: &SubscriptionHandler,
        event: &gpui_base::input::InputEvent,
        window: &mut Window,
        cx: &mut App,
    ) {
        use gpui_base::input::InputEvent;
        self.dispatch_subscription(
            subscription,
            "input",
            window,
            cx,
            |ctx, handler, context| {
                let payload = Object::new(ctx.clone())?;
                match event {
                    InputEvent::PressEnter { secondary, shift } => {
                        payload.set("secondary", *secondary)?;
                        payload.set("shift", *shift)?;
                    }
                    InputEvent::Change
                    | InputEvent::Focus
                    | InputEvent::Blur
                    | InputEvent::PasteWithoutText => {}
                }
                handler.call::<_, ()>((payload, context))
            },
        );
    }

    /// Use the same two-slot array as the calendar's value() method.
    pub(in crate::quickjs) fn dispatch_calendar_event(
        self: &Rc<Self>,
        subscription: &SubscriptionHandler,
        date: gpui_base::Date,
        window: &mut Window,
        cx: &mut App,
    ) {
        use rquickjs::IntoJs as _;
        self.dispatch_subscription(
            subscription,
            "calendar",
            window,
            cx,
            |ctx, handler, context| {
                handler.call::<_, ()>((entities::date_to_parts(date).into_js(ctx)?, context))
            },
        );
    }

    /// Sliders deliver a number or a pair for range controls.
    pub(in crate::quickjs) fn dispatch_slider_event(
        self: &Rc<Self>,
        subscription: &SubscriptionHandler,
        value: gpui_base::slider::SliderValue,
        window: &mut Window,
        cx: &mut App,
    ) {
        use gpui_base::slider::SliderValue;
        use rquickjs::IntoJs as _;
        self.dispatch_subscription(
            subscription,
            "slider",
            window,
            cx,
            |ctx, handler, context| {
                let payload = match value {
                    SliderValue::Single(value) => f64::from(value).into_js(ctx)?,
                    SliderValue::Range(start, end) => {
                        vec![f64::from(start), f64::from(end)].into_js(ctx)?
                    }
                };
                handler.call::<_, ()>((payload, context))
            },
        );
    }

    /// Pixels in child order. GPUI retains the sizes across repaints.
    pub(crate) fn dispatch_resize(
        self: &Rc<Self>,
        id: CallbackId,
        sizes: Vec<f32>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_event(id, "resize", window, cx, |ctx, handler, context| {
            let payload = rquickjs::Array::new(ctx.clone())?;
            for (index, size) in sizes.iter().enumerate() {
                payload.set(index, *size)?;
            }
            handler.call::<_, ()>((payload, context))
        });
    }

    pub(crate) fn callback_application_id(&self, id: CallbackId) -> Option<u64> {
        self.callbacks
            .borrow()
            .get(id)?
            .application
            .as_ref()
            .map(|app| app.id())
    }

    pub(crate) fn dispatch_size_change(
        self: &Rc<Self>,
        id: CallbackId,
        size: gpui::Size<gpui::Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_event(id, "size change", window, cx, |ctx, handler, context| {
            let payload = Object::new(ctx.clone())?;
            payload.set("width", f32::from(size.width))?;
            payload.set("height", f32::from(size.height))?;
            handler.call::<_, ()>((payload, context))
        });
    }

    pub(crate) fn dispatch_mouse_move(
        self: &Rc<Self>,
        id: CallbackId,
        event: &gpui::MouseMoveEvent,
        bounds: gpui::Bounds<gpui::Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_event(id, "mouse move", window, cx, |ctx, handler, context| {
            let payload = Object::new(ctx.clone())?;
            set_pointer_geometry(ctx, &payload, event.position, Some(bounds))?;
            payload.set("modifiers", modifiers_object(ctx, event.modifiers)?)?;
            // Absent when no button is held, so a drag can tell it was
            // released somewhere this element never heard about.
            let pressed = match event.pressed_button {
                Some(gpui::MouseButton::Left) => Some("left"),
                Some(gpui::MouseButton::Right) => Some("right"),
                Some(gpui::MouseButton::Middle) => Some("middle"),
                _ => None,
            };
            if let Some(pressed) = pressed {
                payload.set("pressed_button", pressed)?;
            }
            handler.call::<_, ()>((payload, context))
        });
    }

    pub(crate) fn dispatch_file_drop(
        self: &Rc<Self>,
        id: CallbackId,
        paths: &[std::path::PathBuf],
        window: &mut Window,
        cx: &mut App,
    ) {
        let paths: Vec<String> = paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        self.dispatch_simple_event(id, "file drop", window, cx, move |ctx| {
            let payload = Object::new(ctx.clone())?;
            let files = rquickjs::Array::new(ctx.clone())?;
            for (index, path) in paths.into_iter().enumerate() {
                files.set(index, path)?;
            }
            payload.set("paths", files)?;
            Ok(payload)
        });
    }

    pub(crate) fn dispatch_action(
        self: &Rc<Self>,
        id: CallbackId,
        action: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_simple_event(id, "action", window, cx, move |ctx| {
            let payload = Object::new(ctx.clone())?;
            payload.set("action", action)?;
            Ok(payload)
        });
    }

    /// Before prepaint only the window position is available.
    pub(crate) fn dispatch_mouse_button(
        self: &Rc<Self>,
        id: CallbackId,
        event: ButtonEvent,
        bounds: Option<gpui::Bounds<gpui::Pixels>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_simple_event(id, "mouse button", window, cx, move |ctx| {
            mouse_button_payload(ctx, event, bounds)
        });
    }

    pub(crate) fn dispatch_scroll_wheel(
        self: &Rc<Self>,
        id: CallbackId,
        event: &gpui::ScrollEvent,
        line_height: gpui::Pixels,
        bounds: Option<gpui::Bounds<gpui::Pixels>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let pixels = event.delta.pixel_delta(line_height);
        let lines = match event.delta {
            gpui::ScrollDelta::Lines(lines) => Some(lines),
            gpui::ScrollDelta::Pixels(_) => None,
        };
        let position = event.position;
        let modifiers = event.modifiers;
        let touch_phase = touch_phase_name(event.touch_phase);
        self.dispatch_simple_event(id, "scroll wheel", window, cx, move |ctx| {
            let payload = Object::new(ctx.clone())?;
            let delta = Object::new(ctx.clone())?;
            delta.set("x", f32::from(pixels.x))?;
            delta.set("y", f32::from(pixels.y))?;
            payload.set("delta", delta)?;
            match lines {
                Some(lines) => {
                    let delta_lines = Object::new(ctx.clone())?;
                    delta_lines.set("x", lines.x)?;
                    delta_lines.set("y", lines.y)?;
                    payload.set("delta_lines", delta_lines)?;
                }
                None => payload.set("delta_lines", rquickjs::Undefined)?,
            }
            payload.set("touch_phase", touch_phase)?;
            set_pointer_geometry(ctx, &payload, position, bounds)?;
            payload.set("modifiers", modifiers_object(ctx, modifiers)?)?;
            Ok(payload)
        });
    }

    pub(crate) fn dispatch_pinch(
        self: &Rc<Self>,
        id: CallbackId,
        event: &gpui::PinchEvent,
        bounds: Option<gpui::Bounds<gpui::Pixels>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let delta = event.delta;
        let position = event.position;
        let modifiers = event.modifiers;
        let touch_phase = touch_phase_name(event.phase);
        self.dispatch_simple_event(id, "pinch", window, cx, move |ctx| {
            let payload = Object::new(ctx.clone())?;
            payload.set("delta", delta)?;
            payload.set("touch_phase", touch_phase)?;
            set_pointer_geometry(ctx, &payload, position, bounds)?;
            payload.set("modifiers", modifiers_object(ctx, modifiers)?)?;
            Ok(payload)
        });
    }

    fn dispatch_simple_event(
        self: &Rc<Self>,
        id: CallbackId,
        what: &str,
        window: &mut Window,
        cx: &mut App,
        payload: impl for<'js> FnOnce(&Ctx<'js>) -> JsResult<Object<'js>>,
    ) {
        self.dispatch_event(id, what, window, cx, |ctx, handler, context| {
            handler.call::<_, ()>((payload(ctx)?, context))
        });
    }

    pub(crate) fn dispatch_modifiers_changed(
        self: &Rc<Self>,
        id: CallbackId,
        event: &gpui::ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut App,
    ) {
        let modifiers = event.modifiers;
        let capslock = event.capslock;
        self.dispatch_simple_event(id, "modifiers changed", window, cx, move |ctx| {
            let payload = Object::new(ctx.clone())?;
            payload.set("modifiers", modifiers_object(ctx, modifiers)?)?;
            let capslock_object = Object::new(ctx.clone())?;
            capslock_object.set("on", capslock.on)?;
            payload.set("capslock", capslock_object)?;
            Ok(payload)
        });
    }

    /// Releases omit is_held. The keystroke uses GPUI's canonical binding spelling.
    pub(crate) fn dispatch_key(
        self: &Rc<Self>,
        id: CallbackId,
        keystroke: &gpui::Keystroke,
        is_held: Option<bool>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_event(id, "key", window, cx, |ctx, handler, context| {
            let payload = Object::new(ctx.clone())?;
            payload.set("key", keystroke.key.as_str())?;
            payload.set("keystroke", script_keystroke(keystroke))?;
            match keystroke.key_char.as_deref() {
                Some(char) => payload.set("key_char", char)?,
                None => payload.set("key_char", rquickjs::Undefined)?,
            }
            if let Some(is_held) = is_held {
                payload.set("is_held", is_held)?;
            }
            payload.set("modifiers", modifiers_object(ctx, keystroke.modifiers)?)?;
            handler.call::<_, ()>((payload, context))
        });
    }

    /// A controlled widget reports intent. Its script owns the new value and notification.
    pub(crate) fn dispatch_change(
        self: &Rc<Self>,
        id: CallbackId,
        checked: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_event(id, "change", window, cx, |_, handler, context| {
            handler.call::<_, ()>((checked, context))
        });
    }

    pub(crate) fn dispatch_host_event(
        self: &Rc<Self>,
        id: CallbackId,
        payload: HostValue,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_event(id, "host component", window, cx, |_, handler, context| {
            handler.call::<_, ()>((payload, context))
        });
    }

    /// NumberInput supplies "increment" or "decrement", distinct from checkbox state.
    pub(crate) fn dispatch_step(
        self: &Rc<Self>,
        id: CallbackId,
        action: &'static str,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_event(id, "step", window, cx, |_, handler, context| {
            handler.call::<_, ()>((action, context))
        });
    }

    /// Confirm and dismiss handlers receive an empty payload and cx.
    pub(crate) fn dispatch_signal(
        self: &Rc<Self>,
        id: CallbackId,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.dispatch_event(id, "signal", window, cx, |ctx, handler, context| {
            handler.call::<_, ()>((Object::new(ctx.clone())?, context))
        });
    }
}

fn modifiers_object<'js>(ctx: &Ctx<'js>, modifiers: gpui::Modifiers) -> JsResult<Object<'js>> {
    let object = Object::new(ctx.clone())?;
    object.set("shift", modifiers.shift)?;
    object.set("control", modifiers.control)?;
    object.set("alt", modifiers.alt)?;
    object.set("platform", modifiers.platform)?;
    object.set("function", modifiers.function)?;
    Ok(object)
}

fn mouse_button_payload<'js>(
    ctx: &Ctx<'js>,
    event: ButtonEvent,
    bounds: Option<gpui::Bounds<gpui::Pixels>>,
) -> JsResult<Object<'js>> {
    let ButtonEvent {
        button,
        position,
        click_count,
        modifiers,
    } = event;
    let payload = Object::new(ctx.clone())?;
    payload.set(
        "button",
        match button {
            gpui::MouseButton::Right => "right",
            gpui::MouseButton::Middle => "middle",
            gpui::MouseButton::Navigate(gpui::NavigationDirection::Back) => "back",
            gpui::MouseButton::Navigate(gpui::NavigationDirection::Forward) => "forward",
            _ => "left",
        },
    )?;
    payload.set("click_count", click_count as u32)?;
    set_pointer_geometry(ctx, &payload, position, bounds)?;
    payload.set("modifiers", modifiers_object(ctx, modifiers)?)?;
    Ok(payload)
}

fn touch_phase_name(phase: gpui::TouchPhase) -> &'static str {
    match phase {
        gpui::TouchPhase::Started => "started",
        gpui::TouchPhase::Moved => "moved",
        gpui::TouchPhase::Ended => "ended",
        gpui::TouchPhase::Cancelled => "cancelled",
    }
}

fn set_pointer_geometry<'js>(
    ctx: &Ctx<'js>,
    payload: &Object<'js>,
    position: gpui::Point<gpui::Pixels>,
    bounds: Option<gpui::Bounds<gpui::Pixels>>,
) -> JsResult<()> {
    let window_position = Object::new(ctx.clone())?;
    window_position.set("x", f32::from(position.x))?;
    window_position.set("y", f32::from(position.y))?;
    payload.set("position", window_position)?;
    match bounds {
        Some(bounds) => {
            let local = position - bounds.origin;
            let local_position = Object::new(ctx.clone())?;
            local_position.set("x", f32::from(local.x))?;
            local_position.set("y", f32::from(local.y))?;
            payload.set("local_position", local_position)?;
            let event_bounds = Object::new(ctx.clone())?;
            event_bounds.set("x", f32::from(bounds.origin.x))?;
            event_bounds.set("y", f32::from(bounds.origin.y))?;
            event_bounds.set("width", f32::from(bounds.size.width))?;
            event_bounds.set("height", f32::from(bounds.size.height))?;
            payload.set("bounds", event_bounds)?;
        }
        None => {
            payload.set("local_position", rquickjs::Undefined)?;
            payload.set("bounds", rquickjs::Undefined)?;
        }
    }
    Ok(())
}
