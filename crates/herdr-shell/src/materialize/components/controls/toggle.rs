//! The native button announces pressed state. The script draws it.

use crate::{
    materialize::{MaterializeParts, dispatch_change, tracked_focus},
    quickjs::ShellRuntime,
};
use gpui::{AnyElement, SharedString};
use gpui_base::Toggle;
use std::rc::Rc;

pub(in crate::materialize) fn toggle(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let behavior = parts.keyed("Toggle", &["track_focus", "tab_index", "tab_stop"]);
    let mut toggle = Toggle::new(SharedString::from(id))
        .pressed(behavior.pressed)
        .disabled(behavior.disabled);

    if let Some(focus) = tracked_focus(runtime, behavior, "Toggle") {
        toggle = toggle.track_focus(&focus);
    }
    if let Some(index) = behavior.tab_index {
        toggle = toggle.tab_index(index);
    }
    if let Some(stop) = behavior.tab_stop {
        toggle = toggle.tab_stop(stop);
    }

    if let Some(label) = behavior.accessibility_label.clone() {
        toggle = toggle.accessibility_label(label);
    }

    if let Some(callback) = behavior.on_change {
        let runtime = Rc::downgrade(runtime);
        toggle = toggle.on_change(move |pressed, _, window, cx| {
            dispatch_change(&runtime, callback, pressed, window, cx);
        });
    }

    let toggle = parts.stateful(toggle);
    parts.control(runtime, toggle)
}
