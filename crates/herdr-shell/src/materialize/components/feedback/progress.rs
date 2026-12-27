//! The native value is announced for accessibility. Scripts size and animate the indicator.

use crate::materialize::MaterializeParts;
use gpui::{AnyElement, SharedString};
use gpui_base::{Progress, ProgressIndicator, ProgressTrack};

use crate::materialize::{
    Behavior, StateStyles, finish, warn_ignored_key, warn_unhonoured_a11y, with_active_and_focus,
    with_hover,
};

/// The progress root. Its identity comes from `new(id)`, so `id()` is ignored.
pub(in crate::materialize) fn progress(id: String, parts: Box<MaterializeParts>) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_ignored_key(&behavior, "Progress");
    warn_unhonoured_a11y(&behavior, "Progress", &[]);
    let mut progress = Progress::new(SharedString::from(id)).indeterminate(behavior.indeterminate);

    if let Some(label) = behavior.accessibility_label.clone() {
        progress = progress.accessibility_label(label);
    }

    if let Some(value) = behavior.value {
        progress = progress.value(value);
    }

    let progress = with_hover(progress, &states);
    let progress = with_active_and_focus(progress, &states);
    finish(progress, refinement, children)
}

/// The groove the indicator moves in. Styling is the whole of it.
pub(in crate::materialize) fn progress_track(parts: Box<MaterializeParts>) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_ignored_ops(&behavior, &states, "ProgressTrack");
    finish(ProgressTrack::new(), refinement, children)
}

/// The filled part. The script sizes it from the same number it gave `value`.
pub(in crate::materialize) fn progress_indicator(parts: Box<MaterializeParts>) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_ignored_ops(&behavior, &states, "ProgressIndicator");
    finish(ProgressIndicator::new(), refinement, children)
}

/// Neither part is interactive — they are `Div` with a style and children and
/// nothing else — so a state style on one has nowhere to land. Saying so is
/// better than dropping it without a word.
fn warn_ignored_ops(behavior: &Behavior, states: &StateStyles, component: &str) {
    if let Some(key) = &behavior.key {
        tracing::warn!(
            "id(\"{key}\") is ignored on a {component}: it is not interactive, so it has no \
             state for an identity to keep"
        );
    }
    if states.hover.is_some() || states.active.is_some() || states.focus.is_some() {
        tracing::warn!(
            "state styles on a {component} are ignored; put them on the Progress around it"
        );
    }
}
