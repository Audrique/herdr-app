//! Select and Combobox share builders but announce different key contexts.
//! Script supplies the options, navigation and active descendant. The root
//! handles focus handoff. DatePicker has no key context of its own, so script
//! must also provide a way to open it.

use crate::materialize::MaterializeParts;
use std::rc::Rc;

use gpui::{
    AnyElement, App, FocusHandle, IntoElement, ParentElement, SharedString, StyleRefinement,
    Styled, Window, div, prelude::FluentBuilder as _,
};
use gpui_base::{Combobox, DatePicker, Select};

use crate::{
    materialize::{
        Behavior, Children, StateStyles, content_focus, dispatch_change, dispatch_signal, finish,
        tracked_focus, warn_ignored_key, warn_unhonoured_a11y, warn_unsupported,
        with_active_and_focus, with_hover,
    },
    quickjs::ShellRuntime,
    runtime::entities::EntityHandle,
};

trait ComboboxRoot: Sized {
    const NAME: &'static str;
    fn open(self, open: bool) -> Self;
    fn disabled(self, disabled: bool) -> Self;
    fn focus_handle(self, focus_handle: &FocusHandle) -> Self;
    fn content_focus_handle(self, focus_handle: &FocusHandle) -> Self;
    fn on_open_change(self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self;
    fn on_confirm(self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self;
    fn on_dismiss(self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self;
}

macro_rules! combobox_root {
    ($root:ty) => {
        impl ComboboxRoot for $root {
            const NAME: &'static str = stringify!($root);
            fn open(self, open: bool) -> Self {
                <$root>::open(self, open)
            }
            fn disabled(self, disabled: bool) -> Self {
                <$root>::disabled(self, disabled)
            }
            fn focus_handle(self, focus_handle: &FocusHandle) -> Self {
                <$root>::focus_handle(self, focus_handle)
            }
            fn content_focus_handle(self, focus_handle: &FocusHandle) -> Self {
                <$root>::content_focus_handle(self, focus_handle)
            }
            fn on_open_change(
                self,
                handler: impl Fn(bool, &mut Window, &mut App) + 'static,
            ) -> Self {
                <$root>::on_open_change(self, handler)
            }
            fn on_confirm(self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
                <$root>::on_confirm(self, handler)
            }
            fn on_dismiss(self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
                <$root>::on_dismiss(self, handler)
            }
        }
    };
}

combobox_root!(Select);
combobox_root!(Combobox);

/// A select root. An accessible name is the one thing it has that a `Combobox`
/// does not.
pub(in crate::materialize) fn select(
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
    let root = Select::new(SharedString::from(id))
        .when_some(behavior.accessibility_label.clone(), |root, label| {
            root.accessibility_label(label)
        });
    combobox_root(runtime, root, true, refinement, behavior, states, children)
}

/// A combobox root: a `Select` under another key context, and nothing else.
pub(in crate::materialize) fn combobox(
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
    combobox_root(
        runtime,
        Combobox::new(SharedString::from(id)),
        false,
        refinement,
        behavior,
        states,
        children,
    )
}

fn combobox_root<R>(
    runtime: &Rc<ShellRuntime>,
    root: R,
    names_itself: bool,
    refinement: StyleRefinement,
    behavior: Behavior,
    states: StateStyles,
    children: Children,
) -> AnyElement
where
    R: ComboboxRoot + Styled + ParentElement + IntoElement + 'static,
{
    let component = R::NAME;
    warn_ignored_key(&behavior, component);
    warn_unhonoured_a11y(
        &behavior,
        component,
        &["track_focus", "content_focus_handle"],
    );
    warn_unsupported(
        component,
        &[
            (
                "accessibility_label",
                !names_itself && behavior.accessibility_label.is_some(),
            ),
            ("default_open", behavior.default_open),
            ("overlay_closable", behavior.overlay_closable.is_some()),
            ("anchor", behavior.anchor.is_some()),
            ("mouse_button", behavior.mouse_button.is_some()),
            ("open_delay", behavior.open_delay.is_some()),
            ("close_delay", behavior.close_delay.is_some()),
        ],
    );
    // A `RenderOnce` over a plain `div`, like `Collapsible`: it refines the
    // style it was given and stops there, so there is no interactivity for a
    // hover or a pressed style to attach to.
    if states.hover.is_some() || states.active.is_some() || states.focus.is_some() {
        tracing::warn!(
            "state styles on a {component} are ignored; put them on the element you drew as its \
             trigger"
        );
    }

    let trigger = tracked_focus(runtime, &behavior, component);
    let content = content_focus(runtime, &behavior, component);
    if trigger.is_none() {
        tracing::warn!(
            "a {component} with no `track_focus` handle never takes the keyboard, so Escape, \
             Enter and the arrow keys reach nothing. Give it a FocusHandle and put the same \
             handle on the element you drew as its trigger"
        );
    }

    // A root that was never told an open state is one the script is not
    // controlling, and base has no uncontrolled mode here: `false` is where it
    // starts either way.
    let root = root
        .open(behavior.open.unwrap_or(false))
        .disabled(behavior.disabled)
        .when_some(trigger, |root, trigger| root.focus_handle(&trigger))
        .when_some(content, |root, content| root.content_focus_handle(&content))
        .when_some(behavior.on_open_change, |root, callback| {
            let runtime = Rc::downgrade(runtime);
            root.on_open_change(move |open, window, cx| {
                dispatch_change(&runtime, callback, open, window, cx);
            })
        })
        .when_some(behavior.on_confirm, |root, callback| {
            let runtime = Rc::downgrade(runtime);
            root.on_confirm(move |window, cx| {
                dispatch_signal(&runtime, callback, window, cx);
            })
        })
        .when_some(behavior.on_dismiss, |root, callback| {
            let runtime = Rc::downgrade(runtime);
            root.on_dismiss(move |window, cx| {
                dispatch_signal(&runtime, callback, window, cx);
            })
        });

    finish(root, refinement, children)
}

/// A date-picker root.
///
/// Its focus handle arrives from the constructor rather than from
/// `track_focus`, because base's `DatePicker::new` takes one: a picker with no
/// handle has no trigger the keyboard can reach, and there is no builder to
/// supply one afterwards.
pub(in crate::materialize) fn date_picker(
    runtime: &Rc<ShellRuntime>,
    id: String,
    focus: EntityHandle,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_ignored_key(&behavior, "DatePicker");
    // Nothing is honoured: the picker sets its own combobox role and tracks the
    // constructor's handle in its own `render`, so anything put here would be
    // overwritten a moment later.
    warn_unhonoured_a11y(&behavior, "DatePicker", &[]);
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
    // Unlike the other two roots this one is a `Stateful<Div>` underneath and
    // implements both interactive traits, so the state styles land.
    let picker = with_hover(picker, &states);
    let picker = with_active_and_focus(picker, &states).when_some(
        behavior.on_open_change,
        |picker, callback| {
            let runtime = Rc::downgrade(runtime);
            picker.on_open_change(move |open, window, cx| {
                dispatch_change(&runtime, callback, open, window, cx);
            })
        },
    );

    finish(picker, refinement, children)
}
