//! The native value is announced for accessibility. Scripts size and animate the indicator.

use crate::materialize::MaterializeParts;
use gpui::{AnyElement, SharedString};
use gpui_base::{Progress, ProgressIndicator, ProgressTrack};

use crate::materialize::{Behavior, StateStyles};

pub(in crate::materialize) fn progress(id: String, parts: Box<MaterializeParts>) -> AnyElement {
    let behavior = parts.keyed("Progress", &[]);
    let mut progress = Progress::new(SharedString::from(id)).indeterminate(behavior.indeterminate);

    if let Some(label) = behavior.accessibility_label.clone() {
        progress = progress.accessibility_label(label);
    }

    if let Some(value) = behavior.value {
        progress = progress.value(value);
    }

    let progress = parts.stateful(progress);
    parts.finish(progress)
}

pub(in crate::materialize) fn progress_track(parts: Box<MaterializeParts>) -> AnyElement {
    warn_ignored_ops(&parts.behavior, &parts.states, "ProgressTrack");
    parts.finish(ProgressTrack::new())
}

pub(in crate::materialize) fn progress_indicator(parts: Box<MaterializeParts>) -> AnyElement {
    warn_ignored_ops(&parts.behavior, &parts.states, "ProgressIndicator");
    parts.finish(ProgressIndicator::new())
}

fn warn_ignored_ops(behavior: &Behavior, states: &StateStyles, component: &str) {
    if let Some(key) = &behavior.key {
        tracing::warn!(
            "id(\"{key}\") is ignored on a {component}: it is not interactive, so it has no \
             state for an identity to keep"
        );
    }
    if !states.is_empty() {
        tracing::warn!(
            "state styles on a {component} are ignored; put them on the Progress around it"
        );
    }
}
