pub(crate) mod a11y;
pub(super) mod dispatch;
pub(super) mod focus;
pub(super) mod size;

use crate::materialize::Behavior;
use crate::quickjs::ShellRuntime;
use crate::view::spec::{CallbackId, Component};
use gpui::{
    App, AppContext, Bounds, ParentElement, Pixels, SharedString, StatefulInteractiveElement,
    Window,
};
use gpui_base::ElementExt as _;
use smallvec::SmallVec;
use std::cell::Cell;
use std::rc::Rc;

/// GPUI's own input listeners, for the components that can carry them.
///
/// One function for the whole family rather than one per kind. The alternative
/// was tried: the keyboard was factored out here while the pointer stayed
/// inline in the `div` arm, so every component this was applied to answered
/// keys and silently ignored presses — while the table saying which components
/// honour "input" claimed all of it.
///
/// The bound is `InteractiveElement + ParentElement`: the listeners need the
/// first and the bounds capture needs the second, because `on_prepaint` is a
/// canvas child.
///
/// Wired is not the same as reachable. A key event travels the focus path and
/// a pointer event travels the hitbox, so a component that accepts no script
/// focus handle — `Tab` — hears presses and never hears keys, however well
/// both are wired here. That is a property of the component, reported where
/// focus is.
pub(super) fn with_input_handlers<E>(
    element: E,
    behavior: &Behavior,
    runtime: &Rc<ShellRuntime>,
) -> E
where
    E: StatefulInteractiveElement + ParentElement,
{
    let mut element = element;
    if let Some(paths) = &behavior.drag_paths {
        element = element.on_drag(paths.clone(), |paths, cursor_offset, _, cx| {
            cx.stop_propagation();
            cx.new(|_| crate::view::drag_paths::DraggedPathsPreview {
                paths: paths.clone(),
                cursor_offset,
            })
        });
    }
    if let Some(callback) = behavior.on_drop {
        let runtime = Rc::downgrade(runtime);
        element = element.on_drop(move |paths: &gpui::ExternalPaths, window, cx| {
            if let Some(runtime) = runtime.upgrade() {
                runtime.dispatch_file_drop(callback, paths.paths(), window, cx);
            }
        });
    }
    if let Some(callback) = behavior.on_key_down {
        let runtime = Rc::downgrade(runtime);
        element = element.on_key_down(move |event, window, cx| {
            if let Some(runtime) = runtime.upgrade() {
                runtime.dispatch_key(callback, &event.keystroke, Some(event.is_held), window, cx);
            }
        });
    }
    if let Some(callback) = behavior.on_key_up {
        let runtime = Rc::downgrade(runtime);
        element = element.on_key_up(move |event, window, cx| {
            if let Some(runtime) = runtime.upgrade() {
                runtime.dispatch_key(callback, &event.keystroke, None, window, cx);
            }
        });
    }
    if let Some(callback) = behavior.on_modifiers_changed {
        let runtime = Rc::downgrade(runtime);
        element = element.on_modifiers_changed(move |event, window, cx| {
            if let Some(runtime) = runtime.upgrade() {
                runtime.dispatch_modifiers_changed(callback, event, window, cx);
            }
        });
    }
    // The pointer half. It needs the element's box for `local_position`, and
    // captures it only when something asked.
    if behavior.wants_pointer_geometry() {
        let bounds = Rc::new(Cell::new(None::<Bounds<Pixels>>));
        let writer = Rc::clone(&bounds);
        element = element.on_prepaint(move |value, _, _| writer.set(Some(value)));

        // HERDR: controls need the same hover callbacks as plain layout elements.
        if let Some(callback) = behavior.on_hover {
            let runtime = Rc::downgrade(runtime);
            let bounds = Rc::clone(&bounds);
            element = element.on_hover(move |hovered, window, cx| {
                if !should_dispatch_hover(*hovered, bounds.get(), window.mouse_position()) {
                    return;
                }
                if let Some(runtime) = runtime.upgrade() {
                    runtime.dispatch_change(callback, *hovered, window, cx);
                }
            });
        }
        for (button, callback) in behavior.on_mouse_down.iter().copied() {
            let runtime = Rc::downgrade(runtime);
            let bounds = Rc::clone(&bounds);
            element = element.on_mouse_down(button, move |event, window, cx| {
                dispatch_mouse_button(&runtime, callback, event, bounds.get(), window, cx);
            });
        }
        for (button, callback) in behavior.on_mouse_up.iter().copied() {
            let runtime = Rc::downgrade(runtime);
            let bounds = Rc::clone(&bounds);
            element = element.on_mouse_up(button, move |event, window, cx| {
                dispatch_mouse_button(&runtime, callback, event, bounds.get(), window, cx);
            });
        }
        if let Some(callback) = behavior.on_mouse_down_out {
            let runtime = Rc::downgrade(runtime);
            let bounds = Rc::clone(&bounds);
            element = element.on_mouse_down_out(move |event, window, cx| {
                dispatch_mouse_button(&runtime, callback, event, bounds.get(), window, cx);
            });
        }
        if let Some(callback) = behavior.on_pinch {
            let runtime = Rc::downgrade(runtime);
            let bounds = Rc::clone(&bounds);
            element = element.on_pinch(move |event, window, cx| {
                let Some(runtime) = runtime.upgrade() else {
                    return;
                };
                runtime.dispatch_pinch(callback, event, bounds.get(), window, cx);
            });
        }
        if let Some(callback) = behavior.on_scroll_wheel {
            let runtime = Rc::downgrade(runtime);
            let bounds = Rc::clone(&bounds);
            element = element.on_scroll(move |event, window, cx| {
                let Some(runtime) = runtime.upgrade() else {
                    return;
                };
                // A line delta is converted here rather than in the script,
                // because the line height it needs is the window's and a
                // script has no way to ask for it. Both delta shapes therefore
                // arrive as pixels, and `delta_lines` keeps the original when
                // there was one.
                let line_height = window.line_height();
                runtime.dispatch_scroll_wheel(
                    callback,
                    event,
                    line_height,
                    bounds.get(),
                    window,
                    cx,
                );
            });
        }
    }

    // The context has to be installed before the listeners for the same reason
    // GPUI's own components do it in that order: a keymap predicate is matched
    // against the context stack of the element the dispatch reached, so an
    // element that names its context after registering a listener is an
    // element whose own bindings do not see it.
    if let Some(context) = behavior.key_context.as_deref() {
        // Parsed rather than taken: a key context is a predicate grammar, not
        // a name, and `"my pane"` is not one. Reported rather than refused,
        // because the element is otherwise fine and losing a whole frame to a
        // typo in a context string is the worse trade.
        match gpui::KeyContext::try_from(context) {
            Ok(context) => element = element.key_context(context),
            Err(error) => {
                tracing::error!("`key_context(\"{context}\")` is not a valid key context: {error}")
            }
        }
    }
    // One GPUI listener for every action this element handles, rather than one
    // per action, and the difference is not tidiness.
    //
    // GPUI matches an action listener by `TypeId` and, during the bubble
    // phase, stops the dispatch after the first listener it finds: an action
    // is handled once, by the innermost element that claims it. That is right
    // when every action is its own Rust type, which is how GPUI's own actions
    // work. Every script action is one `ShellAction`, so two registrations on
    // one element would be two listeners with the same `TypeId` — and the
    // first would swallow every action, including the ones meant for the
    // second, which would then never run at all.
    //
    // So the routing that GPUI does by type is done here by id, in one
    // listener. An action this element does not handle re-opens propagation,
    // which is what lets it carry on to an element further out — the behavior
    // a per-action listener would have had.
    if !behavior.on_action.is_empty() {
        let runtime = Rc::downgrade(runtime);
        let handlers: SmallVec<[(SharedString, CallbackId); 1]> = behavior.on_action.clone();
        element =
            element.on_action::<crate::view::action::ShellAction>(move |action, window, cx| {
                let Some((_, callback)) = handlers
                    .iter()
                    .find(|(wanted, _)| wanted.as_ref() == action.id())
                else {
                    cx.propagate();
                    return;
                };
                if let Some(runtime) = runtime.upgrade() {
                    runtime.dispatch_action(*callback, action.id(), window, cx);
                }
            });
    }
    element
}

pub(super) fn with_window_mouse(
    element: gpui::Div,
    behavior: &Behavior,
    runtime: &Rc<ShellRuntime>,
) -> gpui::Div {
    let moves = behavior.on_window_mouse_move;
    let ups = &behavior.on_window_mouse_up;
    if moves.is_none() && ups.is_empty() {
        return element;
    }
    let ups = ups.clone();
    let runtime = Rc::downgrade(runtime);
    element.on_paint(move |bounds, window, _| {
        if let Some(callback) = moves {
            let runtime = runtime.clone();
            window.observe_mouse_event(move |event: &gpui::MouseMoveEvent, window, cx| {
                if let Some(runtime) = runtime.upgrade() {
                    runtime.dispatch_mouse_move(callback, event, bounds, window, cx);
                }
            });
        }
        for (button, callback) in ups {
            let runtime = runtime.clone();
            window.observe_mouse_event(move |event: &gpui::MouseUpEvent, window, cx| {
                if event.button == button {
                    dispatch_mouse_button(&runtime, callback, event, Some(bounds), window, cx);
                }
            });
        }
    })
}

fn dispatch_mouse_button(
    runtime: &std::rc::Weak<ShellRuntime>,
    callback: CallbackId,
    event: impl Into<crate::quickjs::ButtonEvent>,
    bounds: Option<Bounds<Pixels>>,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(runtime) = runtime.upgrade() {
        runtime.dispatch_mouse_button(callback, event.into(), bounds, window, cx);
    }
}

// Only flex builders expose the element that owns these GPUI listeners.
pub(super) fn warn_unhonoured_input(component: &Component, behavior: &Behavior) {
    if honours_input(component) {
        return;
    }
    let asked = [
        ("on_key_down", behavior.on_key_down.is_some()),
        ("on_key_up", behavior.on_key_up.is_some()),
        ("on_drop", behavior.on_drop.is_some()),
        ("drag_paths", behavior.drag_paths.is_some()),
        (
            "on_modifiers_changed",
            behavior.on_modifiers_changed.is_some(),
        ),
        ("on_mouse_down", !behavior.on_mouse_down.is_empty()),
        ("on_mouse_up", !behavior.on_mouse_up.is_empty()),
        ("on_mouse_down_out", behavior.on_mouse_down_out.is_some()),
        ("on_scroll_wheel", behavior.on_scroll_wheel.is_some()),
        ("on_pinch", behavior.on_pinch.is_some()),
        ("on_action", !behavior.on_action.is_empty()),
        ("key_context", behavior.key_context.is_some()),
    ];
    for (method, called) in asked {
        if called {
            tracing::warn!(
                "`{method}` is not wired on a {}: the shell installs GPUI's input listeners                  on the element it owns outright, which is a plain `div`, `h_flex` or                  `v_flex`. Wrap it and write `{method}` on the wrapper",
                component.name()
            );
        }
    }
}

/// The components [`with_input_handlers`] is applied to.
///
/// Every one implements `InteractiveElement` and `ParentElement`, which is what
/// the listeners and the bounds capture need, and every one is something a
/// script puts input on. The rest either build no interactive base
/// (`Collapsible`, `Progress`) or own the keyboard themselves (`Input`,
/// `Select`, `OtpInput`), where a second set of listeners would fight the
/// first. Widening this is one call per component, not a new mechanism.
///
/// Wired is not the same as reachable. A key event travels the focus path, so
/// a component that accepts no script focus handle — `Tab` — hears presses and
/// never hears keys. That is a property of the component, reported where focus
/// is, not something this list can express.
fn honours_input(component: &Component) -> bool {
    matches!(
        component,
        Component::Div
            | Component::HFlex
            | Component::VFlex
            | Component::Button(_)
            | Component::Link(_)
            | Component::Checkbox(_)
            | Component::Switch(_)
            | Component::Radio(_)
            | Component::Toggle(_)
            | Component::Tabs(_)
            | Component::Tab(_)
    )
}

/// Whether a hover transition from this snapshot still describes the pointer.
///
/// GPUI can deliver an outgoing snapshot's `false` after a callback rebuilt
/// the element under a stationary pointer. The outgoing bounds still describe
/// that pointer, so only that exit is stale; entries and exits outside the box
/// remain real transitions.
pub(super) fn should_dispatch_hover(
    hovered: bool,
    bounds: Option<Bounds<Pixels>>,
    mouse_position: gpui::Point<Pixels>,
) -> bool {
    hovered || !bounds.is_some_and(|bounds| bounds.contains(&mouse_position))
}
