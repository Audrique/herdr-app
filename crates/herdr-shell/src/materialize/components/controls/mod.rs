pub(super) mod group;
pub(super) mod radio;
pub(super) mod slider;
pub(super) mod toggle;

use super::feedback;
use crate::materialize::{MaterializeParts, dispatch_change, dispatch_click, tracked_focus};
use crate::quickjs::ShellRuntime;
use gpui::{AnyElement, SharedString, Window};
use gpui_base::{Button, Checkbox, CheckboxState, Link, Switch};
use std::rc::Rc;

#[inline(never)]
pub(super) fn button(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
    window: &mut Window,
) -> AnyElement {
    let behavior = parts.keyed("Button", &["track_focus", "tab_index", "tab_stop", "role"]);
    let mut button = Button::new(SharedString::from(id))
        .disabled(behavior.disabled)
        .selected(behavior.selected);

    if let Some(label) = behavior.accessibility_label.clone() {
        button = button.accessibility_label(label);
    }

    // Base's own builders, not GPUI's: `Button::render` builds the
    // focus handle it tracks from these three fields, so the trait
    // methods of the same name would be overwritten a moment later.
    if let Some(focus) = tracked_focus(runtime, behavior, "Button") {
        button = button.track_focus(&focus);
    }
    if let Some(index) = behavior.tab_index {
        button = button.tab_index(index);
    }
    if let Some(stop) = behavior.tab_stop {
        button = button.tab_stop(stop);
    }
    // `Button::role` overrides the implicit `Role::Button`, which is
    // what makes a button that opens a menu announce itself as one.
    if let Some(role) = behavior.role {
        button = button.role(role);
    }

    if let Some(callback) = behavior.on_click {
        let runtime = Rc::downgrade(runtime);
        button = button.on_click(move |event, window, cx| {
            dispatch_click(&runtime, callback, event, window, cx);
        });
    }

    let button = parts.stateful(button);
    let button = feedback::tooltip::with_tooltip(button, behavior, window);
    parts.control(runtime, button)
}

#[inline(never)]
pub(super) fn link(
    runtime: &Rc<ShellRuntime>,
    id: String,
    policy: Rc<crate::Policy>,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let behavior = parts.keyed("Link", &["tab_index", "tab_stop"]);
    let mut link = Link::new(SharedString::from(id)).disabled(behavior.disabled);
    if let Some(label) = behavior.accessibility_label.clone() {
        link = link.accessibility_label(label);
    }
    if let Some(index) = behavior.tab_index {
        link = link.tab_index(index);
    }
    if let Some(stop) = behavior.tab_stop {
        link = link.tab_stop(stop);
    }
    if let Some(href) = behavior.href.clone() {
        link = link
            .href(href)
            .open_with(move |href, _, _, cx| policy.open_url(href, cx));
    }
    if let Some(callback) = behavior.on_click {
        let runtime = Rc::downgrade(runtime);
        link = link.on_activate(move |event, window, cx| {
            dispatch_click(&runtime, callback, event, window, cx);
        });
    }
    let link = parts.stateful(link);
    parts.control(runtime, link)
}

#[inline(never)]
pub(super) fn checkbox(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let behavior = parts.keyed(
        "Checkbox",
        &["track_focus", "tab_index", "tab_stop", "role"],
    );
    let mut checkbox = Checkbox::new(SharedString::from(id))
        .disabled(behavior.disabled)
        .checked(behavior.checked);

    if let Some(label) = behavior.accessibility_label.clone() {
        checkbox = checkbox.accessibility_label(label);
    }

    if let Some(focus) = tracked_focus(runtime, behavior, "Checkbox") {
        checkbox = checkbox.track_focus(&focus);
    }
    if let Some(index) = behavior.tab_index {
        checkbox = checkbox.tab_index(index);
    }
    if let Some(stop) = behavior.tab_stop {
        checkbox = checkbox.tab_stop(stop);
    }
    // The override is what turns a checkbox into a menu item that
    // carries a check, which is a different announcement.
    if let Some(role) = behavior.role {
        checkbox = checkbox.role(role);
    }

    if let Some(callback) = behavior.on_change {
        let runtime = Rc::downgrade(runtime);
        checkbox = checkbox.on_change(move |state, _, window, cx| {
            dispatch_change(
                &runtime,
                callback,
                matches!(state, CheckboxState::Checked),
                window,
                cx,
            );
        });
    }

    let checkbox = parts.stateful(checkbox);
    parts.control(runtime, checkbox)
}

#[inline(never)]
pub(super) fn switch(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let behavior = parts.keyed("Switch", &["tab_index", "tab_stop"]);
    let mut switch = Switch::new(SharedString::from(id))
        .disabled(behavior.disabled)
        .checked(behavior.checked);

    if let Some(index) = behavior.tab_index {
        switch = switch.tab_index(index);
    }
    if let Some(stop) = behavior.tab_stop {
        switch = switch.tab_stop(stop);
    }

    if let Some(callback) = behavior.on_change {
        let runtime = Rc::downgrade(runtime);
        switch = switch.on_change(move |checked, _, window, cx| {
            dispatch_change(&runtime, callback, checked, window, cx);
        });
    }

    // SwitchTrack owns interaction on this control.
    if !parts.states.is_empty() {
        tracing::warn!("state styles on a Switch are ignored; style the row around it instead");
    }
    parts.control(runtime, switch)
}
