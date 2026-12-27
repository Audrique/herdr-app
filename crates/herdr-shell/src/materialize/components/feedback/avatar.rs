//! Construct the typed image from its path and styles. The fallback can
//! also contain ordinary children. GPUI chooses which slot to display.

use crate::materialize::{MaterializeParts, RenderNode};

use gpui::{
    AnyElement, App, IntoElement as _, ParentElement as _, Refineable as _, Styled as _, Window,
    div, prelude::FluentBuilder as _,
};
use gpui_base::{Avatar, AvatarFallback, AvatarImage};

use crate::materialize::{resolve_slot, take_slot_spec, warn_unhonoured_a11y};
use crate::view::spec::{Component, SpecArena, SpecId};

/// The avatar root.
#[inline(never)]
pub(in crate::materialize) fn avatar(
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
    warn_unhonoured_a11y(&behavior, "Avatar", &["accessibility_label"]);

    // `Avatar` is `Styled` and `InteractiveElement` but not stateful, so a
    // hover or active style has no element state to key off. Said rather than
    // dropped, as everywhere else.
    if states.hover.is_some() || states.active.is_some() || states.focus.is_some() {
        tracing::warn!("state styles on an Avatar are ignored; put them on the element around it");
    }

    let image = take_slot_spec(&mut slot_specs, "image");
    let fallback = take_slot_spec(&mut slot_specs, "fallback");
    for (name, _) in slot_specs.iter() {
        tracing::warn!(
            "Avatar has no `{name}` slot, so the element given to it is not rendered at all: \
             a slot element is not drawn as an ordinary child"
        );
    }
    if image.is_none() && fallback.is_none() {
        tracing::warn!(
            "an Avatar with neither an `image` nor a `fallback` slot draws nothing: base \
             renders one or the other and has no picture of its own"
        );
    }

    let mut element = Avatar::new()
        .when_some(
            image.and_then(|slot| avatar_image(source.arena, slot, window, cx)),
            Avatar::image,
        )
        .when_some(
            fallback.map(|slot| avatar_fallback(source, slot, window, cx)),
            Avatar::fallback,
        );
    element.style().refine(&refinement);
    // Ordinary children are drawn beside whichever slot won, which is where a
    // badge or a status dot goes.
    let mut element = element.into_any_element();
    if !children.is_empty() {
        let mut wrapper = div();
        wrapper.extend(std::iter::once(element));
        wrapper.extend(children);
        element = wrapper.into_any_element();
    }
    element
}

/// The image slot, rebuilt as the concrete type `Avatar::image` takes.
///
/// A slot filled with anything but `AvatarImage.new(path)` has no path to build
/// from, so it is reported and dropped rather than silently rendered as a
/// child: a slot element is detached from the tree, and a dropped one would
/// simply vanish.
fn avatar_image(
    arena: &SpecArena,
    slot: SpecId,
    window: &mut Window,
    cx: &mut App,
) -> Option<AvatarImage> {
    let node = arena.node(slot)?;
    let Some(Component::AvatarImage(path)) = node.component() else {
        tracing::warn!(
            "an Avatar's `image` slot must be an AvatarImage.new(path); a {} there is not \
             rendered at all",
            node.component().map(Component::name).unwrap_or("(nothing)")
        );
        return None;
    };
    let (refinement, _, _) = resolve_slot(arena, slot, "AvatarImage", window, cx);
    let mut image = AvatarImage::new(gpui::SharedString::from(path.clone()));
    image.style().refine(&refinement);
    Some(image)
}

/// The fallback slot, rebuilt as the concrete type `Avatar::fallback` takes.
fn avatar_fallback(
    source: RenderNode<'_>,
    slot: SpecId,

    window: &mut Window,
    cx: &mut App,
) -> AvatarFallback {
    let mut fallback = AvatarFallback::new();
    let Some(node) = source.arena.node(slot) else {
        return fallback;
    };
    if !matches!(node.component(), Some(Component::AvatarFallback)) {
        tracing::warn!(
            "an Avatar's `fallback` slot must be an AvatarFallback.new(); a {} there loses \
             whatever it draws itself",
            node.component().map(Component::name).unwrap_or("(nothing)")
        );
    }
    let (refinement, _, _) = resolve_slot(source.arena, slot, "AvatarFallback", window, cx);
    fallback.style().refine(&refinement);
    fallback.extend(source.children(node, window, cx));
    fallback
}

pub(in crate::materialize) fn orphan(component: &str) -> AnyElement {
    tracing::warn!(
        "{component} belongs in an Avatar's slot: `Avatar.new().image(...)` or \
         `.fallback(...)`. Used as an ordinary child it draws nothing"
    );
    div().into_any_element()
}
