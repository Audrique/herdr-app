//! The retained input owns focus and text. GPUI supplies the step buttons
//! and keyboard actions. Decorate those buttons from the slot descriptions
//! so their handlers survive. Unstyled buttons have no hit area. If the editor
//! slot is absent, use the retained state to provide a bare input.

use crate::materialize::{MaterializeParts, RenderNode, take_slot_spec};
use std::rc::Rc;

use gpui::{
    AnyElement, App, IntoElement as _, ParentElement as _, Refineable as _, SharedString,
    StyleRefinement, Styled as _, Window, div, prelude::FluentBuilder as _,
};
use gpui_base::{Button, NumberInput, StepAction, StyledExt as _, input::Input};

use crate::{
    materialize::{
        Children, StateStyles, apply_motion, element_id, finish, resolve_ops, warn_ignored_key,
        warn_unhonoured_a11y, with_active_and_focus, with_hover,
    },
    runtime::entities::EntityHandle,
    view::spec::{Component, SpecId},
};

// Eleven arguments, because this is the one component that reads its slots
// unmaterialized: the arena, the ambient text color and the two GPUI contexts
// are what `materialize_node` would otherwise have already spent on its behalf.
#[inline(never)]
pub(in crate::materialize) fn number_input(
    source: RenderNode<'_>,
    handle: EntityHandle,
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
    let runtime = source.runtime;
    warn_ignored_key(&behavior, "NumberInput");
    warn_unhonoured_a11y(&behavior, "NumberInput", &[]);

    let Some(state) = runtime.entities().input(handle) else {
        tracing::error!("input handle {handle} is no longer live");
        return div().into_any_element();
    };

    if states.hover.is_some() || states.active.is_some() || states.focus.is_some() {
        tracing::warn!(
            "state styles on a NumberInput are ignored; put them on the step buttons, which are \
             interactive, or on the row around the control"
        );
    }

    let editor = take_slot_spec(&mut slot_specs, "input");
    let decrement = take_slot_spec(&mut slot_specs, "decrement_button");
    let increment = take_slot_spec(&mut slot_specs, "increment_button");
    for (name, _) in slot_specs.iter() {
        tracing::warn!(
            "NumberInput has no `{name}` slot, so the element given to it is not rendered at \
             all: a slot element is not drawn as an ordinary child"
        );
    }

    let editor = match editor {
        Some(slot) => source.element(slot, window, cx),
        // Base supplies no editor of its own, so an unfilled slot would leave a
        // frame with nothing to type into. The bare editor for the state the
        // control already holds is the only thing it could mean — and it is the
        // bare one on purpose: `Input.new(state)` is the *framed* editor, and a
        // frame inside this frame draws two borders.
        None => Input::new(&state).into_any_element(),
    };
    let decrement =
        decrement.map(|slot| Decoration::resolve(source, slot, "decrement_button", window, cx));
    let increment =
        increment.map(|slot| Decoration::resolve(source, slot, "increment_button", window, cx));
    if decrement.is_none() || increment.is_none() {
        tracing::warn!(
            "a NumberInput whose `decrement_button` or `increment_button` slot is empty draws \
             that step button with no size and no content: base's Button is unstyled, so an \
             undecorated one cannot be seen and cannot be pressed"
        );
    }

    let element = NumberInput::new(&state)
        .disabled(behavior.disabled)
        .input(editor)
        .when(behavior.controls_right, NumberInput::controls_right)
        .when_some(decrement, |input, decoration| {
            input.decrement_button(move |button| decoration.apply(button))
        })
        .when_some(increment, |input, decoration| {
            input.increment_button(move |button| decoration.apply(button))
        })
        .when_some(behavior.on_step, |input, callback| {
            let runtime = Rc::downgrade(runtime);
            input.on_step(move |action, window, cx| {
                let Some(runtime) = runtime.upgrade() else {
                    return;
                };
                runtime.dispatch_step(
                    callback,
                    match action {
                        StepAction::Increment => "increment",
                        StepAction::Decrement => "decrement",
                    },
                    window,
                    cx,
                );
            })
        });

    finish(element, refinement, children)
}

/// A described element, resolved into the parts that can be moved onto a
/// `Button` somebody else constructed.
#[derive(Default)]
struct Decoration {
    /// Set when the slot was filled with `h_flex()` or `v_flex()`. Those two
    /// carry their layout in the constructor rather than in a recorded op, so
    /// it has to be reapplied before the script's own styles refine over it.
    flex: Option<gpui::Axis>,
    refinement: StyleRefinement,
    states: StateStyles,
    accessibility_label: Option<SharedString>,
    children: Children,
}

impl Decoration {
    fn resolve(
        source: RenderNode<'_>,
        slot: SpecId,
        name: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let Some(node) = source.arena.node(slot) else {
            return Self::default();
        };
        let Some(component) = node.component() else {
            return Self::default();
        };

        let (mut refinement, behavior, states, motions, inner) = resolve_ops(source.arena, node);
        // Motion is sampled against an identity the same way every other node's
        // is; the script's own name for the slot wins over its address for the
        // same reason it does there.
        apply_motion(
            element_id(slot, behavior.key.clone()),
            &motions,
            &mut refinement,
            window,
            cx,
        );

        let flex = match component {
            Component::Div => None,
            Component::HFlex => Some(gpui::Axis::Horizontal),
            Component::VFlex => Some(gpui::Axis::Vertical),
            Component::Button(id) => {
                tracing::warn!(
                    "the id in Button.new(\"{id}\") is dropped in a NumberInput's `{name}` slot: \
                     base builds the step button and identifies it, and only the styles and the \
                     children written here are carried onto it. An h_flex() says the same thing \
                     without an id nobody reads"
                );
                None
            }
            other => {
                tracing::warn!(
                    "a NumberInput's `{name}` slot supplies the styles and the children of the \
                     step button base builds, so a {} put there loses whatever it draws itself. \
                     Wrap it in an h_flex()",
                    other.name()
                );
                None
            }
        };

        for (method, called) in [
            ("disabled", behavior.disabled),
            ("on_click", behavior.on_click.is_some()),
        ] {
            if called {
                tracing::warn!(
                    "`{method}` on a NumberInput's `{name}` slot is overwritten: base chains its \
                     own onto the decorated button, because the control owns whether stepping is \
                     allowed and what a press does"
                );
            }
        }
        for (inner, _) in inner.iter() {
            tracing::warn!(
                "a step button has no `{inner}` slot, so the element given to it is not rendered \
                 at all"
            );
        }

        let inherited = refinement.text.color.unwrap_or(source.inherited);
        Self {
            flex,
            refinement,
            states,
            accessibility_label: behavior.accessibility_label,
            children: RenderNode {
                inherited,
                ..source
            }
            .children(node, window, cx),
        }
    }

    /// Replays the description onto the button base built.
    fn apply(self, button: Button) -> Button {
        let button = with_hover(button, &self.states);
        let mut button = with_active_and_focus(button, &self.states);
        if let Some(axis) = self.flex {
            button = match axis {
                gpui::Axis::Horizontal => button.h_flex(),
                gpui::Axis::Vertical => button.v_flex(),
            };
        }
        // Honoured rather than warned about, unlike `disabled`: base sets no
        // label on the step buttons, and an icon-only one announces nothing
        // without it.
        if let Some(label) = self.accessibility_label {
            button = button.accessibility_label(label);
        }
        button.style().refine(&self.refinement);
        button.extend(self.children);
        button
    }
}
