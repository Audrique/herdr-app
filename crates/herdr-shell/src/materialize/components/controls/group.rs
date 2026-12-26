//! The script owns selection. Only override native orientation when requested,
//! so radio groups default to vertical and toggle groups to horizontal.

use crate::materialize::MaterializeParts;
use gpui::{AnyElement, SharedString};
use gpui_base::{RadioGroup, ToggleGroup};

use crate::materialize::{
    finish, warn_ignored_key, warn_unhonoured_a11y, with_active_and_focus, with_hover,
};

/// A set of radios. Its identity comes from `new(id)`, so `id()` is ignored.
pub(in crate::materialize) fn radio_group(id: String, parts: Box<MaterializeParts>) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_ignored_key(&behavior, "RadioGroup");
    warn_unhonoured_a11y(&behavior, "RadioGroup", &[]);
    let mut group = RadioGroup::new(SharedString::from(id));
    if let Some(axis) = behavior.axis {
        group = group.axis(axis);
    }

    let group = with_hover(group, &states);
    let group = with_active_and_focus(group, &states);
    finish(group, refinement, children)
}

/// A set of toggles, announced as a toolbar. Identified by `new(id)`.
pub(in crate::materialize) fn toggle_group(id: String, parts: Box<MaterializeParts>) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_ignored_key(&behavior, "ToggleGroup");
    warn_unhonoured_a11y(&behavior, "ToggleGroup", &[]);
    let mut group = ToggleGroup::new(SharedString::from(id));
    if let Some(axis) = behavior.axis {
        group = group.axis(axis);
    }

    let group = with_hover(group, &states);
    let group = with_active_and_focus(group, &states);
    finish(group, refinement, children)
}
