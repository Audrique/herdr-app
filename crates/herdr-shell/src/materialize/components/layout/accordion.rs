//! GPUI takes a typed header, trigger and panel. Resolve their descriptions
//! here so the item's open state reaches both the trigger and the panel.

use crate::materialize::{MaterializeParts, RenderNode};
use std::rc::Rc;

use gpui::{
    AnyElement, App, IntoElement as _, ParentElement as _, Refineable as _, SharedString,
    Styled as _, Window, div, prelude::FluentBuilder as _,
};
use gpui_base::{Accordion, AccordionHeader, AccordionItem, AccordionPanel, AccordionTrigger};

use crate::materialize::{resolve_slot, take_slot_spec, warn_unhonoured_a11y};
use crate::view::spec::{Component, SpecId};

/// The accordion root: a group holding items, and nothing else.
#[inline(never)]
pub(in crate::materialize) fn accordion(id: &str, parts: Box<MaterializeParts>) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        children,
        ..
    } = *parts;
    warn_unhonoured_a11y(&behavior, "Accordion", &[]);
    let mut element = Accordion::new(SharedString::from(id.to_owned()));
    element.style().refine(&refinement);
    element.extend(children);
    element.into_any_element()
}

/// One item, with its header and panel rebuilt from their descriptions.
#[inline(never)]
pub(in crate::materialize) fn accordion_item(
    source: RenderNode<'_>,
    parts: Box<MaterializeParts>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        mut slot_specs,
        children,
        ..
    } = *parts;
    warn_unhonoured_a11y(&behavior, "AccordionItem", &[]);
    if states.hover.is_some() || states.active.is_some() || states.focus.is_some() {
        tracing::warn!(
            "state styles on an AccordionItem are ignored; put them on the trigger, which is \
             the interactive part"
        );
    }

    // An item with no `open` is a closed one: base has no uncontrolled mode,
    // and the script owns which item is showing.
    let open = behavior.open.unwrap_or(false);
    let header = take_slot_spec(&mut slot_specs, "header");
    let panel = take_slot_spec(&mut slot_specs, "panel");
    for (name, _) in slot_specs.iter() {
        tracing::warn!(
            "AccordionItem has no `{name}` slot, so the element given to it is not rendered \
             at all: a slot element is not drawn as an ordinary child"
        );
    }
    if header.is_none() {
        tracing::warn!(
            "an AccordionItem with no `header` slot has nothing to open it: the trigger lives \
             in the header, and base draws none of its own"
        );
    }

    let mut element = AccordionItem::new()
        .open(open)
        .disabled(behavior.disabled)
        .when_some(
            header.map(|slot| accordion_header(source, slot, window, cx)),
            AccordionItem::header,
        )
        .when_some(
            panel.map(|slot| accordion_panel(source, slot, window, cx)),
            AccordionItem::panel,
        );
    element.style().refine(&refinement);
    element.extend(children);
    element.into_any_element()
}

/// The heading, rebuilt around the trigger in its own slot.
fn accordion_header(
    source: RenderNode<'_>,
    slot: SpecId,

    window: &mut Window,
    cx: &mut App,
) -> AccordionHeader {
    let Some(node) = source.arena.node(slot) else {
        return AccordionHeader::new(placeholder_trigger(slot));
    };
    if !matches!(node.component(), Some(Component::AccordionHeader)) {
        tracing::warn!(
            "an AccordionItem's `header` slot must be an AccordionHeader.new(trigger); a {} \
             there loses whatever it draws itself",
            node.component().map(Component::name).unwrap_or("(nothing)")
        );
    }

    let (refinement, behavior, mut slots) =
        resolve_slot(source.arena, slot, "AccordionHeader", window, cx);
    let trigger = take_slot_spec(&mut slots, "trigger")
        .map(|slot| accordion_trigger(source, slot, window, cx))
        // `AccordionHeader::new` takes a trigger and there is no way not to
        // give it one, so a header built without one gets an empty button
        // rather than the whole item disappearing.
        .unwrap_or_else(|| placeholder_trigger(slot));

    let mut header = AccordionHeader::new(trigger);
    // The heading level is announced, not drawn, and base defaults it to 3.
    if let Some(level) = behavior.aria_level {
        header = header.level(level);
    }
    if let Some(key) = behavior.key.clone() {
        header = header.id(key);
    }
    header.style().refine(&refinement);
    header.extend(source.children(node, window, cx));
    header
}

/// The button, rebuilt with the handler that asks for the other state.
fn accordion_trigger(
    source: RenderNode<'_>,
    slot: SpecId,

    window: &mut Window,
    cx: &mut App,
) -> AccordionTrigger {
    let Some(node) = source.arena.node(slot) else {
        return placeholder_trigger(slot);
    };
    let id = match node.component() {
        Some(Component::AccordionTrigger(id)) => SharedString::from(id.clone()),
        other => {
            tracing::warn!(
                "an AccordionHeader's `trigger` must be an AccordionTrigger.new(id); a {} there \
                 is not rendered at all",
                other.map(Component::name).unwrap_or("(nothing)")
            );
            placeholder_trigger_id(slot)
        }
    };

    let (refinement, behavior, _) =
        resolve_slot(source.arena, slot, "AccordionTrigger", window, cx);
    let mut trigger = AccordionTrigger::new(id);
    // `open` and `disabled` come from the item, which passes its own down over
    // whatever was set here — so they are not read off the trigger at all.
    if let Some(callback) = behavior.on_change {
        let runtime = Rc::downgrade(source.runtime);
        trigger = trigger.on_change(move |open, _, window, cx| {
            if let Some(runtime) = runtime.upgrade() {
                runtime.dispatch_change(callback, open, window, cx);
            }
        });
    } else {
        tracing::warn!(
            "an AccordionTrigger with no `on_change` cannot open anything: the item's `open` \
             is the script's, and this is what asks it to flip"
        );
    }
    trigger.style().refine(&refinement);
    trigger.extend(source.children(node, window, cx));
    trigger
}

/// The region, rebuilt from its description.
fn accordion_panel(
    source: RenderNode<'_>,
    slot: SpecId,

    window: &mut Window,
    cx: &mut App,
) -> AccordionPanel {
    let mut panel = AccordionPanel::new();
    let Some(node) = source.arena.node(slot) else {
        return panel;
    };
    if !matches!(node.component(), Some(Component::AccordionPanel)) {
        tracing::warn!(
            "an AccordionItem's `panel` slot must be an AccordionPanel.new(); a {} there loses \
             whatever it draws itself",
            node.component().map(Component::name).unwrap_or("(nothing)")
        );
    }

    let (refinement, behavior, _) = resolve_slot(source.arena, slot, "AccordionPanel", window, cx);
    // The item passes its own `open` down, so the only state read here is
    // whether a shut panel stays in the tree — which is how its content keeps
    // its scroll position and its focus across a close and reopen.
    if behavior.keep_mounted {
        panel = panel.keep_mounted(true);
    }
    if let Some(key) = behavior.key.clone() {
        panel = panel.id(key);
    }
    panel.style().refine(&refinement);
    panel.extend(source.children(node, window, cx));
    panel
}

/// The empty button a malformed header falls back to.
///
/// Keyed by the slot's address rather than by a fixed name, because two items
/// that both went wrong would otherwise be two elements sharing one id — GPUI
/// keys element state by that, so the second would inherit the first's. An
/// error path is where a script is already confused; handing it a second,
/// unrelated symptom is not the moment.
fn placeholder_trigger(slot: SpecId) -> AccordionTrigger {
    AccordionTrigger::new(placeholder_trigger_id(slot))
}

fn placeholder_trigger_id(slot: SpecId) -> SharedString {
    SharedString::from(format!("accordion-trigger-{slot}"))
}

/// A part reached outside the arrangement it belongs to.
pub(in crate::materialize) fn orphan(component: &str, expected: &str) -> AnyElement {
    tracing::warn!("{component} belongs in {expected}. Used as an ordinary child it draws nothing");
    div().into_any_element()
}
