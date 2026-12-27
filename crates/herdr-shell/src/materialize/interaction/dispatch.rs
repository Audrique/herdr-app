use crate::quickjs::ShellRuntime;
use crate::view::spec::CallbackId;
use gpui::{App, Window};
use std::rc::Weak;

/// Hands a resizable group's panel sizes, in pixels, to the script.
///
/// Base's own callback is given the `ResizableState` entity; a script has no
/// handle for one, and the sizes are the whole of what that entity is read for
/// here.
pub(in crate::materialize) fn dispatch_resize(
    runtime: &Weak<ShellRuntime>,
    callback: CallbackId,
    sizes: Vec<f32>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(runtime) = runtime.upgrade() else {
        return;
    };
    runtime.dispatch_resize(callback, sizes, window, cx);
}

pub(in crate::materialize) fn dispatch_change(
    runtime: &Weak<ShellRuntime>,
    callback: CallbackId,
    checked: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(runtime) = runtime.upgrade() else {
        return;
    };
    runtime.dispatch_change(callback, checked, window, cx);
}

/// A callback with nothing to report but that it happened.
///
/// `on_confirm` and `on_dismiss` carry no payload: the combobox root holds no
/// value, so the only news is the action itself. The script still receives the
/// `(payload, cx)` pair every other handler takes, with an empty payload, so
/// that a handler written as `(_, cx) => …` reads the same everywhere.
pub(in crate::materialize) fn dispatch_signal(
    runtime: &Weak<ShellRuntime>,
    callback: CallbackId,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(runtime) = runtime.upgrade() else {
        return;
    };
    runtime.dispatch_signal(callback, window, cx);
}

pub(in crate::materialize) fn dispatch_click(
    runtime: &Weak<ShellRuntime>,
    callback: CallbackId,
    event: &gpui::ClickEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(runtime) = runtime.upgrade() else {
        return;
    };
    runtime.dispatch_click(callback, event, window, cx);
}
