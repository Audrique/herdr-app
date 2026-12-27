//! The native `gpui-fps` performance overlay.

use crate::materialize::MaterializeParts;
use gpui::{AnyElement, IntoElement as _, prelude::FluentBuilder as _};

use crate::materialize::{warn_unhonoured_a11y, warn_without_surface};

pub(in crate::materialize) fn fps_monitor(
    parts: Box<MaterializeParts>,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_unhonoured_a11y(&behavior, "fps_monitor", &[]);
    warn_without_surface("fps_monitor", &refinement, &states, &children);

    gpui_fps::fps_monitor(window, cx)
        .when_some(behavior.anchor, |monitor, anchor| monitor.anchor(anchor))
        .when_some(behavior.frame_budget, |monitor, budget| {
            monitor.frame_budget(budget)
        })
        .into_any_element()
}
