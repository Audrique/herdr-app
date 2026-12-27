//! Keep the trigger and content in the same render tree so a notification
//! updates both. A controlled, closed popover skips only its content.
//! An uncontrolled popover delegates visibility to the native component.

use crate::materialize::MaterializeParts;
use crate::view::spec::methods::Slot;
use std::rc::Rc;

use gpui::{
    AnyElement, InteractiveElement as _, IntoElement as _, ParentElement as _, Refineable as _,
    SharedString, Styled as _, div, prelude::FluentBuilder as _,
};
use gpui_base::{HoverCard, Popover, Popup};

use crate::{
    materialize::{
        dispatch_change, take_slot, tracked_focus, warn_ignored_key, warn_unread_slots,
        warn_unsupported, warn_without_surface, with_aria, with_gpui_focus,
    },
    quickjs::ShellRuntime,
};

fn anchor_slots(
    parts: &mut MaterializeParts,
    name: &str,
) -> (Option<AnyElement>, Option<AnyElement>) {
    let trigger = take_slot(&mut parts.slots, Slot::Trigger);
    let content = take_slot(&mut parts.slots, Slot::Content);
    warn_unread_slots(&parts.slots, name);
    (trigger, content)
}

pub(in crate::materialize) fn popup(
    runtime: &Rc<ShellRuntime>,
    id: String,
    mut parts: Box<MaterializeParts>,
) -> AnyElement {
    let (trigger, content) = anchor_slots(&mut parts, "Popup");
    let behavior = &parts.behavior;
    warn_ignored_key(behavior, "Popup");
    warn_unsupported(
        "Popup",
        &[
            ("open", behavior.open.is_some()),
            ("default_open", behavior.default_open),
            ("overlay_closable", behavior.overlay_closable.is_some()),
            ("mouse_button", behavior.mouse_button.is_some()),
            ("open_delay", behavior.open_delay.is_some()),
            ("close_delay", behavior.close_delay.is_some()),
            ("on_open_change", behavior.on_open_change.is_some()),
            ("disabled", behavior.disabled),
        ],
    );

    if !parts.children.is_empty() {
        tracing::warn!(
            "a Popup renders its trigger and its `content` slot and nothing else, so the {} \
             ordinary children given to it are dropped",
            parts.children.len()
        );
    }
    let mut popup = Popup::new(
        SharedString::from(id),
        trigger.unwrap_or_else(|| div().into_any_element()),
    )
    .when_some(behavior.anchor, |popup, anchor| popup.anchor(anchor))
    .when_some(content, |popup, content| popup.content(content));
    popup.style().refine(&parts.refinement);
    let focus = tracked_focus(runtime, behavior, "Popup");
    let popup = with_gpui_focus(popup, behavior, focus.as_ref());
    parts
        .stateful(with_aria(popup, behavior))
        .into_any_element()
}

pub(in crate::materialize) fn popover(
    runtime: &Rc<ShellRuntime>,
    id: String,
    mut parts: Box<MaterializeParts>,
) -> AnyElement {
    let (trigger, content) = anchor_slots(&mut parts, "Popover");
    let behavior = parts.keyed("Popover", &["track_focus"]);
    warn_without_surface("Popover", &parts.refinement, &parts.states, &parts.children);
    warn_unsupported(
        "Popover",
        &[
            ("open_delay", behavior.open_delay.is_some()),
            ("close_delay", behavior.close_delay.is_some()),
        ],
    );
    if trigger.is_none() {
        tracing::warn!(
            "a Popover with no `trigger` renders nothing: the trigger is the whole of what is \
             on screen while the surface is closed"
        );
    }

    Popover::new(SharedString::from(id))
        .default_open(behavior.default_open)
        .when_some(trigger, |popover, trigger| {
            // A script trigger can be any element and need not implement Selectable.
            popover.trigger_with(move |_, _, _| trigger)
        })
        .when_some(behavior.open, |popover, open| popover.open(open))
        .when_some(behavior.anchor, |popover, anchor| popover.anchor(anchor))
        .when_some(behavior.mouse_button, |popover, button| {
            popover.mouse_button(button)
        })
        .when_some(behavior.overlay_closable, |popover, closable| {
            popover.overlay_closable(closable)
        })
        .when_some(
            tracked_focus(runtime, behavior, "Popover"),
            |popover, focus| popover.track_focus(&focus),
        )
        .when_some(content, |popover, content| {
            popover.content(move |_, _, _| content)
        })
        .when_some(behavior.on_open_change, |popover, callback| {
            let runtime = Rc::downgrade(runtime);
            popover.on_open_change(move |open, window, cx| {
                dispatch_change(&runtime, callback, *open, window, cx);
            })
        })
        .into_any_element()
}

pub(in crate::materialize) fn hover_card(
    runtime: &Rc<ShellRuntime>,
    id: String,
    mut parts: Box<MaterializeParts>,
) -> AnyElement {
    let (trigger, content) = anchor_slots(&mut parts, "HoverCard");
    let behavior = parts.keyed("HoverCard", &[]);
    warn_without_surface(
        "HoverCard",
        &parts.refinement,
        &parts.states,
        &parts.children,
    );
    warn_unsupported(
        "HoverCard",
        &[
            ("open", behavior.open.is_some()),
            ("default_open", behavior.default_open),
            ("overlay_closable", behavior.overlay_closable.is_some()),
            ("mouse_button", behavior.mouse_button.is_some()),
        ],
    );
    if trigger.is_none() {
        tracing::warn!(
            "a HoverCard with no `trigger` renders nothing, and there is nothing to hover"
        );
    }

    HoverCard::new(SharedString::from(id))
        .when_some(trigger, |card, trigger| card.trigger(trigger))
        .when_some(behavior.anchor, |card, anchor| card.anchor(anchor))
        .when_some(behavior.open_delay, |card, delay| card.open_delay(delay))
        .when_some(behavior.close_delay, |card, delay| card.close_delay(delay))
        .when_some(content, |card, content| {
            // The native hover listener needs a stateful wrapper around the script content.
            card.content(move |_, _, _| div().id("content").child(content))
        })
        .when_some(behavior.on_open_change, |card, callback| {
            let runtime = Rc::downgrade(runtime);
            card.on_open_change(move |open, window, cx| {
                // The timer still holds the card mutably. Defer so a script can update it again.
                let runtime = runtime.clone();
                let open = *open;
                window.defer(cx, move |window, cx| {
                    dispatch_change(&runtime, callback, open, window, cx);
                });
            })
        })
        .into_any_element()
}
