//! Select and Combobox share builders but announce different key contexts.
//! Script supplies the options, navigation and active descendant. The root
//! handles focus handoff. DatePicker has no key context of its own, so script
//! must also provide a way to open it.

use crate::{
    materialize::{
        MaterializeParts, content_focus, dispatch_change, dispatch_signal, tracked_focus,
        warn_unsupported,
    },
    quickjs::ShellRuntime,
    runtime::entities::EntityHandle,
};
use gpui::{AnyElement, FocusHandle, IntoElement, SharedString, div, prelude::FluentBuilder as _};
use gpui_base::{Combobox, DatePicker, Select};
use std::rc::Rc;

fn picker_focus(
    runtime: &Rc<ShellRuntime>,
    parts: &MaterializeParts,
    component: &str,
) -> (Option<FocusHandle>, Option<FocusHandle>) {
    let behavior = parts.keyed(component, &["track_focus", "content_focus_handle"]);
    warn_unsupported(
        component,
        &[
            ("default_open", behavior.default_open),
            ("overlay_closable", behavior.overlay_closable.is_some()),
            ("anchor", behavior.anchor.is_some()),
            ("mouse_button", behavior.mouse_button.is_some()),
            ("open_delay", behavior.open_delay.is_some()),
            ("close_delay", behavior.close_delay.is_some()),
        ],
    );
    if !parts.states.is_empty() {
        tracing::warn!(
            "state styles on a {component} are ignored; put them on the element you drew as its \
             trigger"
        );
    }

    let trigger = tracked_focus(runtime, behavior, component);
    let content = content_focus(runtime, behavior, component);
    if trigger.is_none() {
        tracing::warn!(
            "a {component} with no `track_focus` handle never takes the keyboard, so Escape, \
             Enter and the arrow keys reach nothing. Give it a FocusHandle and put the same \
             handle on the element you drew as its trigger"
        );
    }

    (trigger, content)
}

// Select and Combobox have identical builders but no shared GPUI trait.
macro_rules! picker {
    ($root:expr, $name:literal, $parts:ident, $runtime:ident) => {{
        let (trigger, content) = picker_focus($runtime, &$parts, $name);
        let behavior = &$parts.behavior;
        let root = $root
            .open(behavior.open.unwrap_or(false))
            .disabled(behavior.disabled)
            .when_some(trigger, |root, trigger| root.focus_handle(&trigger))
            .when_some(content, |root, content| root.content_focus_handle(&content))
            .when_some(behavior.on_open_change, |root, callback| {
                let runtime = Rc::downgrade($runtime);
                root.on_open_change(move |open, window, cx| {
                    dispatch_change(&runtime, callback, open, window, cx)
                })
            })
            .when_some(behavior.on_confirm, |root, callback| {
                let runtime = Rc::downgrade($runtime);
                root.on_confirm(move |window, cx| dispatch_signal(&runtime, callback, window, cx))
            })
            .when_some(behavior.on_dismiss, |root, callback| {
                let runtime = Rc::downgrade($runtime);
                root.on_dismiss(move |window, cx| dispatch_signal(&runtime, callback, window, cx))
            });
        $parts.finish(root)
    }};
}

pub(in crate::materialize) fn select(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let root = Select::new(SharedString::from(id))
        .when_some(parts.behavior.accessibility_label.clone(), |root, label| {
            root.accessibility_label(label)
        });
    picker!(root, "Select", parts, runtime)
}

pub(in crate::materialize) fn combobox(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    warn_unsupported(
        "Combobox",
        &[(
            "accessibility_label",
            parts.behavior.accessibility_label.is_some(),
        )],
    );
    picker!(
        Combobox::new(SharedString::from(id)),
        "Combobox",
        parts,
        runtime
    )
}

pub(in crate::materialize) fn date_picker(
    runtime: &Rc<ShellRuntime>,
    id: String,
    focus: EntityHandle,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    // DatePicker installs its own role and tracks the constructor's handle.
    let behavior = parts.keyed("DatePicker", &[]);
    warn_unsupported(
        "DatePicker",
        &[
            (
                "accessibility_label",
                behavior.accessibility_label.is_some(),
            ),
            ("on_confirm", behavior.on_confirm.is_some()),
            ("on_dismiss", behavior.on_dismiss.is_some()),
            ("default_open", behavior.default_open),
            ("overlay_closable", behavior.overlay_closable.is_some()),
            ("anchor", behavior.anchor.is_some()),
            ("mouse_button", behavior.mouse_button.is_some()),
        ],
    );

    let Some(focus) = runtime.entities().focus(focus) else {
        tracing::error!(
            "the focus handle given to DatePicker.new(\"{id}\", handle) has been released, so \
             there is no trigger left for the keyboard to reach and the picker is not rendered"
        );
        return div().into_any_element();
    };

    let picker = DatePicker::new(SharedString::from(id), &focus)
        .open(behavior.open.unwrap_or(false))
        .disabled(behavior.disabled);
    let picker = parts
        .stateful(picker)
        .when_some(behavior.on_open_change, |picker, callback| {
            let runtime = Rc::downgrade(runtime);
            picker.on_open_change(move |open, window, cx| {
                dispatch_change(&runtime, callback, open, window, cx);
            })
        });

    parts.finish(picker)
}
