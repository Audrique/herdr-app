//! Selection belongs to the script. Set positions describe the complete tab list to screen readers.

use crate::{
    materialize::{MaterializeParts, dispatch_click},
    quickjs::ShellRuntime,
};
use gpui::{AnyElement, SharedString};
use gpui_base::{Tab, Tabs};
use std::rc::Rc;

pub(in crate::materialize) fn tab_list(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    parts.keyed("Tabs", &[]);
    let tabs = Tabs::new(SharedString::from(id)).tab_stop(false);
    let tabs = parts.stateful(tabs);
    parts.control(runtime, tabs)
}

pub(in crate::materialize) fn tab(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let behavior = parts.keyed("Tab", &[]);
    let mut tab = Tab::new(SharedString::from(id))
        .selected(behavior.selected)
        .disabled(behavior.disabled);

    if let Some(label) = behavior.accessibility_label.clone() {
        tab = tab.accessibility_label(label);
    }

    if let Some((position, size)) = behavior.position_in_set {
        tab = tab.set_position(position, size);
    }

    if let Some(callback) = behavior.on_click {
        let runtime = Rc::downgrade(runtime);
        tab = tab.on_click(move |event, window, cx| {
            dispatch_click(&runtime, callback, event, window, cx);
        });
    }

    let tab = parts.stateful(tab);
    parts.control(runtime, tab)
}
