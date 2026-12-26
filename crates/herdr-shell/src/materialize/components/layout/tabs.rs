//! Selection belongs to the script. Set positions describe the complete tab list to screen readers.

use crate::materialize::MaterializeParts;
use std::rc::Rc;

use gpui::{AnyElement, SharedString};
use gpui_base::{Tab, Tabs};

use crate::{
    materialize::{
        dispatch_click, finish, warn_ignored_key, warn_unhonoured_a11y, with_active_and_focus,
        with_hover, with_input_handlers,
    },
    quickjs::ShellRuntime,
};

/// The tab list. Its identity comes from `new(id)`, so `id()` is ignored.
pub(in crate::materialize) fn tab_list(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_ignored_key(&behavior, "Tabs");
    warn_unhonoured_a11y(&behavior, "Tabs", &[]);
    let tabs = Tabs::new(SharedString::from(id)).tab_stop(false);
    let tabs = with_hover(tabs, &states);
    let tabs = with_active_and_focus(tabs, &states);
    let tabs = with_input_handlers(tabs, &behavior, runtime);
    finish(tabs, refinement, children)
}

/// One tab. Controlled: `selected(...)` in, `on_click(...)` out.
pub(in crate::materialize) fn tab(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_ignored_key(&behavior, "Tab");
    warn_unhonoured_a11y(&behavior, "Tab", &[]);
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

    let tab = with_hover(tab, &states);
    let tab = with_active_and_focus(tab, &states);
    let tab = with_input_handlers(tab, &behavior, runtime);
    finish(tab, refinement, children)
}
