//! The script owns selection. Only override native orientation when requested,
//! so radio groups default to vertical and toggle groups to horizontal.

use crate::materialize::MaterializeParts;
use gpui::{AnyElement, SharedString};
use gpui_base::{RadioGroup, ToggleGroup};

pub(in crate::materialize) fn radio_group(id: String, parts: Box<MaterializeParts>) -> AnyElement {
    let behavior = parts.keyed("RadioGroup", &[]);
    let mut group = RadioGroup::new(SharedString::from(id));
    if let Some(axis) = behavior.axis {
        group = group.axis(axis);
    }

    let group = parts.stateful(group);
    parts.finish(group)
}

pub(in crate::materialize) fn toggle_group(id: String, parts: Box<MaterializeParts>) -> AnyElement {
    let behavior = parts.keyed("ToggleGroup", &[]);
    let mut group = ToggleGroup::new(SharedString::from(id));
    if let Some(axis) = behavior.axis {
        group = group.axis(axis);
    }

    let group = parts.stateful(group);
    parts.finish(group)
}
