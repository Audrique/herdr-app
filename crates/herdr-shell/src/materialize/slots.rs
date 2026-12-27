use super::{SlotSpecs, Slots};
use crate::materialize::motion::apply_motion;
use crate::materialize::operations::resolve_ops;
use crate::materialize::{Behavior, RenderNode, element_id};
use crate::view::spec::methods::Slot;
use crate::view::spec::{Component, SpecArena, SpecId};
use gpui::{App, StyleRefinement, Window};

pub(super) fn build(
    source: &RenderNode<'_>,
    component: &Component,
    open: Option<bool>,
    specs: &SlotSpecs,
    window: &mut Window,
    cx: &mut App,
) -> Slots {
    let slots = specs
        .iter()
        .filter(|(name, _)| needs_element(component, *name, open))
        .map(|(name, slot)| (*name, source.element(*slot, window, cx)))
        .collect();
    if !matches!(
        component,
        Component::Collapsible
            | Component::Popover(_)
            | Component::HoverCard(_)
            | Component::Popup(_)
    ) {
        warn_unread_slots(&slots, component.name());
    }
    slots
}

fn needs_element(component: &Component, name: Slot, open: Option<bool>) -> bool {
    match component {
        Component::NumberInput(_) | Component::Avatar | Component::AccordionItem => false,
        Component::Collapsible => open == Some(true),
        // The trigger always stays mounted. Native state controls an unspecified popover.
        Component::Popover(_) if name == Slot::Content => open != Some(false),
        _ => true,
    }
}

/// Concrete slots inherit motion identity. Rebuilt values have no interactivity
/// for state styles, so report those at the same point as unused nested slots.
pub(in crate::materialize) fn resolve_slot(
    arena: &SpecArena,
    slot: SpecId,
    part: &str,
    window: &mut Window,
    cx: &mut App,
) -> (StyleRefinement, Behavior, SlotSpecs) {
    let Some(node) = arena.node(slot) else {
        return (
            StyleRefinement::default(),
            Behavior::default(),
            SlotSpecs::new(),
        );
    };
    let (mut refinement, behavior, states, motions, inner) = resolve_ops(arena, node);
    apply_motion(
        element_id(slot, behavior.key.clone()),
        &motions,
        &mut refinement,
        window,
        cx,
    );
    if states.hover.is_some() || states.active.is_some() || states.focus.is_some() {
        tracing::warn!(
            "state styles on a {part} are ignored: it is rebuilt from its description as a \
             value, so there is no interactive element here for a hover or a press to land \
             on. Put them on an element around it"
        );
    }
    (refinement, behavior, inner)
}

pub(super) fn take_slot<T>(slots: &mut Slots<T>, name: Slot) -> Option<T> {
    slots
        .iter()
        .position(|(slot, _)| *slot == name)
        .map(|index| slots.remove(index).1)
}

pub(super) fn warn_unread_slots(slots: &Slots, component: &str) {
    for (name, _) in slots.iter() {
        tracing::warn!(
            "{component} has no `{name}` slot, so the element given to it is not rendered \
             at all: a slot element is not drawn as an ordinary child"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_collapsible_does_not_materialize_its_content_slot() {
        for open in [None, Some(false)] {
            assert!(!needs_element(&Component::Collapsible, Slot::Content, open));
        }
        assert!(needs_element(
            &Component::Collapsible,
            Slot::Content,
            Some(true)
        ));
        assert!(needs_element(&Component::Div, Slot::Content, None));
    }

    #[test]
    fn a_controlled_popover_can_skip_its_content_but_never_its_trigger() {
        let popover = Component::Popover("actions".into());
        for open in [None, Some(true), Some(false)] {
            assert!(needs_element(&popover, Slot::Trigger, open));
            assert_eq!(
                needs_element(&popover, Slot::Content, open),
                open != Some(false)
            );
        }
    }

    #[test]
    fn typed_parents_build_their_own_slots_once() {
        assert!(!needs_element(&Component::Avatar, Slot::Image, None));
        assert!(!needs_element(
            &Component::AccordionItem,
            Slot::Panel,
            Some(true)
        ));
        assert!(!needs_element(
            &Component::NumberInput(1),
            Slot::IncrementButton,
            None
        ));
    }
}
