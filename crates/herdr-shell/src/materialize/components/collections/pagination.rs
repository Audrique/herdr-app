//! The script owns the current page and renders the page buttons.

use crate::materialize::MaterializeParts;
use gpui::{
    AnyElement, IntoElement as _, ParentElement as _, Refineable as _, SharedString, Styled as _,
};
use gpui_base::{Pagination, PaginationState};

use crate::materialize::warn_unhonoured_a11y;

/// The pagination root.
pub(in crate::materialize) fn pagination(id: &str, parts: Box<MaterializeParts>) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_unhonoured_a11y(&behavior, "Pagination", &["accessibility_label"]);
    if states.hover.is_some() || states.active.is_some() || states.focus.is_some() {
        tracing::warn!(
            "state styles on a Pagination are ignored; put them on the page buttons inside it, \
             which are the interactive elements"
        );
    }

    // `Pagination::new` requires a state, and its `render` does not read one:
    // the root announces the label and lays out its children, and that is all.
    // So this is a placeholder to satisfy the constructor, not a number the
    // control shows — the page a script is on lives in the script, and reaches
    // the screen through the buttons it builds from `pagination_items`.
    //
    // If base ever announces the position from the state — "page 3 of 20" is
    // the obvious thing to add — this stops being adequate and the shell has
    // to carry the two numbers across. There is no announcement to regress
    // today, so there is nothing to carry yet.
    let mut element = Pagination::new(
        SharedString::from(id.to_owned()),
        PaginationState::new(1, 1),
    );
    if let Some(label) = behavior.accessibility_label.clone() {
        element = element.accessibility_label(label);
    }
    element.style().refine(&refinement);
    element.extend(children);
    element.into_any_element()
}
