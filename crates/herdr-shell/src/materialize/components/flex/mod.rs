mod scroll;
use super::{collections, feedback, layout};
use scroll::Scrollable;

use crate::components::registry::Children;
use crate::materialize::interaction::dispatch::dispatch_click;
use crate::materialize::interaction::focus::{tracked_focus, with_aria, with_gpui_focus};
use crate::materialize::interaction::size::observe_size;
use crate::materialize::interaction::{with_input_handlers, with_window_mouse};
use crate::materialize::{
    MaterializeParts, checking, element_id, finish, with_active_and_focus, with_hover,
};
use crate::quickjs::ShellRuntime;
use crate::view::spec::SpecId;
use gpui::{
    AnyElement, App, Bounds, InteractiveElement, IntoElement, ParentElement, Pixels,
    Refineable as _, StatefulInteractiveElement, Styled, Window,
};
use gpui_base::ElementExt as _;
use gpui_base::ScrollbarAxis;
use std::cell::Cell;
use std::rc::Rc;

#[inline(never)]
pub(super) fn build(
    runtime: &Rc<ShellRuntime>,
    id: SpecId,
    element: gpui::Div,
    parts: Box<MaterializeParts>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    let element = with_window_mouse(with_hover(element, &states), &behavior, runtime);
    if behavior.key.is_none()
        && !states.needs_identity()
        && !behavior.needs_identity()
        && behavior.on_click.is_none()
        && behavior.on_size_change.is_none()
        && !behavior.scroll_x
        && !behavior.scroll_y
    {
        return finish(element, refinement, children);
    }

    // Keep script child indices ahead of the invisible geometry observers
    // installed by pointer handlers.
    let (element, children) = if behavior.virtual_scroll.is_some() {
        (element.children(children), Children::new())
    } else {
        (element, children)
    };
    let scroll_x = behavior.scroll_x;
    let scroll_y = behavior.scroll_y;
    let focus = tracked_focus(runtime, &behavior, "div");
    let identity = element_id(id, behavior.key.clone());
    let stateful = element.id(identity.clone());
    let stateful = with_gpui_focus(stateful, &behavior, focus.as_ref());
    let stateful = with_input_handlers(stateful, &behavior, runtime);
    let stateful = layout::dock::with_commands(stateful, &behavior, runtime, cx);
    let stateful = with_aria(stateful, &behavior);
    let mut stateful = with_active_and_focus(stateful, &states);
    if !behavior.disabled
        && let Some(callback) = behavior.on_click
    {
        let runtime = Rc::downgrade(runtime);
        stateful = stateful.on_click(move |event, window, cx| {
            dispatch_click(&runtime, callback, event, window, cx);
        });
    }
    if let Some(callback) = behavior.on_mouse_move {
        let bounds = Rc::new(Cell::new(None::<Bounds<Pixels>>));
        let bounds_writer = Rc::clone(&bounds);
        stateful = stateful.on_prepaint(move |value, _, _| bounds_writer.set(Some(value)));
        let runtime = Rc::downgrade(runtime);
        stateful = stateful.on_mouse_move(move |event, window, cx| {
            let Some(bounds) = bounds.get() else { return };
            if let Some(runtime) = runtime.upgrade() {
                runtime.dispatch_mouse_move(callback, event, bounds, window, cx);
            }
        });
    }
    let stateful = feedback::tooltip::with_tooltip(stateful, &behavior, window);
    let scroll_handle = behavior
        .virtual_scroll
        .filter(|_| scroll_x || scroll_y)
        .and_then(|handle| {
            let entities = runtime.entities();
            let scroll = entities.scroll(handle)?;
            if !checking() {
                entities.record_scroll_layout(handle);
            }
            Some(scroll)
        });
    if behavior.scrollbar {
        let mut stateful = stateful;
        stateful.style().refine(&refinement);
        stateful.extend(children);
        let element = match (scroll_x, scroll_y) {
            (true, true) => Scrollable::new(stateful, ScrollbarAxis::Both)
                .id(identity.clone())
                .mode(behavior.scrollbar_mode)
                .track_scroll(scroll_handle.clone())
                .into_any_element(),
            (true, false) => Scrollable::new(stateful, ScrollbarAxis::Horizontal)
                .id(identity.clone())
                .mode(behavior.scrollbar_mode)
                .track_scroll(scroll_handle.clone())
                .into_any_element(),
            (false, true) => Scrollable::new(stateful, ScrollbarAxis::Vertical)
                .id(identity.clone())
                .mode(behavior.scrollbar_mode)
                .track_scroll(scroll_handle.clone())
                .into_any_element(),
            (false, false) => stateful.into_any_element(),
        };
        return observe_size(
            element,
            identity,
            behavior.on_size_change,
            runtime,
            window,
            cx,
        );
    }
    // The scroll position lives in window element state under this element's
    // own identity, which is the slot an explicit `Scrollbar` elsewhere in the
    // tree looks in when the script gives it the same name. The
    // `overflow_*_scrollbar` path above is deliberately left out of this: its
    // `Scrollable` owns a position of its own, on the inner area it builds.
    let stateful = match (scroll_x, scroll_y) {
        (true, true) => collections::scrollbar::track_scroll_position(
            stateful,
            &identity,
            scroll_handle.clone(),
            window,
            cx,
        )
        .overflow_scroll(),
        (true, false) => collections::scrollbar::track_scroll_position(
            stateful,
            &identity,
            scroll_handle.clone(),
            window,
            cx,
        )
        .overflow_x_scroll(),
        (false, true) => collections::scrollbar::track_scroll_position(
            stateful,
            &identity,
            scroll_handle.clone(),
            window,
            cx,
        )
        .overflow_y_scroll(),
        (false, false) => stateful,
    };
    observe_size(
        finish(stateful, refinement, children),
        identity,
        behavior.on_size_change,
        runtime,
        window,
        cx,
    )
}
