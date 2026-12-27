pub(super) mod group;
pub(super) mod radio;
pub(super) mod slider;
pub(super) mod toggle;

use super::feedback;

use crate::materialize::interaction::dispatch::{dispatch_change, dispatch_click};
use crate::materialize::interaction::focus::{tracked_focus, warn_unhonoured_a11y};
use crate::materialize::interaction::with_input_handlers;
use crate::materialize::{
    MaterializeParts, finish, warn_ignored_key, with_active_and_focus, with_hover,
};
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
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_ignored_key(&behavior, "Button");
    warn_unhonoured_a11y(
        &behavior,
        "Button",
        &["track_focus", "tab_index", "tab_stop", "role"],
    );
    let mut button = Button::new(SharedString::from(id))
        .disabled(behavior.disabled)
        .selected(behavior.selected);

    if let Some(label) = behavior.accessibility_label.clone() {
        button = button.accessibility_label(label);
    }

    // Base's own builders, not GPUI's: `Button::render` builds the
    // focus handle it tracks from these three fields, so the trait
    // methods of the same name would be overwritten a moment later.
    if let Some(focus) = tracked_focus(runtime, &behavior, "Button") {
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

    let button = with_hover(button, &states);
    let button = with_active_and_focus(button, &states);
    let button = feedback::tooltip::with_tooltip(button, &behavior, window);
    let button = with_input_handlers(button, &behavior, runtime);
    finish(button, refinement, children)
}

#[inline(never)]
pub(super) fn link(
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
    warn_ignored_key(&behavior, "Link");
    // No `track_focus`: base's `Link` builds its own keyed handle and
    // has no builder to replace it, so a script's handle would name a
    // focus target the link never focuses.
    warn_unhonoured_a11y(&behavior, "Link", &["tab_index", "tab_stop"]);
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
            .open_with(|href, _, _, cx| cx.open_url(href));
    }
    if let Some(callback) = behavior.on_click {
        let runtime = Rc::downgrade(runtime);
        link = link.on_activate(move |event, window, cx| {
            dispatch_click(&runtime, callback, event, window, cx);
        });
    }
    let link = with_hover(link, &states);
    let link = with_active_and_focus(link, &states);
    let link = with_input_handlers(link, &behavior, runtime);
    finish(link, refinement, children)
}

#[inline(never)]
pub(super) fn checkbox(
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
    warn_ignored_key(&behavior, "Checkbox");
    warn_unhonoured_a11y(
        &behavior,
        "Checkbox",
        &["track_focus", "tab_index", "tab_stop", "role"],
    );
    let mut checkbox = Checkbox::new(SharedString::from(id))
        .disabled(behavior.disabled)
        .checked(behavior.checked);

    if let Some(label) = behavior.accessibility_label.clone() {
        checkbox = checkbox.accessibility_label(label);
    }

    if let Some(focus) = tracked_focus(runtime, &behavior, "Checkbox") {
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

    let checkbox = with_hover(checkbox, &states);
    let checkbox = with_active_and_focus(checkbox, &states);
    let checkbox = with_input_handlers(checkbox, &behavior, runtime);
    finish(checkbox, refinement, children)
}

#[inline(never)]
pub(super) fn switch(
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
    warn_ignored_key(&behavior, "Switch");
    // Like `Link`, `Switch` builds its own keyed focus handle and
    // announces `Role::Switch` itself.
    warn_unhonoured_a11y(&behavior, "Switch", &["tab_index", "tab_stop"]);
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

    // `Switch` itself is not interactive — `SwitchTrack` is — so a
    // state style on the switch root has nowhere to land. Saying so is
    // better than dropping it without a word.
    if states.hover.is_some() || states.active.is_some() || states.focus.is_some() {
        tracing::warn!("state styles on a Switch are ignored; style the row around it instead");
    }
    let switch = with_input_handlers(switch, &behavior, runtime);
    finish(switch, refinement, children)
}
