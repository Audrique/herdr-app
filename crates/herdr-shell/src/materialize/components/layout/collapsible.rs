//! Keep ordinary children mounted while the named content slot is closed.

use crate::materialize::MaterializeParts;
use gpui::{
    AnyElement, IntoElement as _, ParentElement as _, Refineable as _, Styled as _,
    prelude::FluentBuilder as _,
};
use gpui_base::Collapsible;

use crate::materialize::{take_slot, warn_unhonoured_a11y, warn_unread_slots};

/// The collapsible root. It has no `new(id)`, so `id()` is not ignored here:
/// it names the element for motion, which is the one thing an identity buys on
/// something neither interactive nor stateful.
pub(in crate::materialize) fn collapsible(parts: Box<MaterializeParts>) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        mut slots,
        children,
        ..
    } = *parts;
    let content = take_slot(&mut slots, "content");
    warn_unread_slots(&slots, "Collapsible");
    warn_unhonoured_a11y(&behavior, "Collapsible", &[]);

    // `Collapsible` implements `Styled` and `ParentElement` and stops there —
    // it is a `RenderOnce` over a plain `div`, not an interactive element — so
    // hover, active and focus have nowhere to land. As with `Switch`, saying so
    // beats dropping them without a word.
    if states.hover.is_some() || states.active.is_some() || states.focus.is_some() {
        tracing::warn!(
            "state styles on a Collapsible are ignored; put them on the element around it"
        );
    }

    // Ordinary children first, then the content — base renders both in the
    // order the builder was called, and the description cannot say where among
    // its children the script wanted the slot. Below is the answer that matches
    // what a collapsible is: the always-visible header is a child, and the part
    // that appears is under it.
    // A collapsible has no uncontrolled mode, so a script that never said is a
    // script that meant closed.
    let mut element = Collapsible::new().open(behavior.open.unwrap_or(false));
    element.style().refine(&refinement);
    element.extend(children);
    element
        .when_some(content, |collapsible, content| collapsible.content(content))
        .into_any_element()
}
