use crate::materialize::motion::MotionProperty;
use crate::materialize::{Behavior, checking};
use crate::runtime::value::checked_milliseconds;
use gpui::{App, StyleRefinement, Window};
use gpui_base::animation::{ease_in_cubic, ease_in_out_cubic, ease_out_cubic};
use std::cell::RefCell;
use std::time::Duration;

// Loops that cannot run in the scene sample their values during a native
// redraw. The view requests its next redraw when the loop needs another step.
pub(in crate::materialize) struct Loop {
    pub(in crate::materialize) property: MotionProperty,
    pub(in crate::materialize) from: f32,
    pub(in crate::materialize) to: f32,
    pub(in crate::materialize) period: f64,
    pub(in crate::materialize) easing: String,
}

/// Shared phase for loops that sample their values during materialization.
fn loop_clock_ms() -> f64 {
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    EPOCH
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f64()
        * 1000.0
}

thread_local! {
    static LOOP_WAKES: RefCell<std::collections::HashMap<gpui::EntityId, std::time::Instant>> =
        RefCell::new(std::collections::HashMap::new());
}

pub(in crate::materialize) fn svg_animation(
    behavior: &mut Behavior,
    refinement: &mut StyleRefinement,
) -> Option<gpui::TimedTransformation> {
    use gpui::{Easing, TimedTransformation, Transformation};

    if checking() {
        return None;
    }
    if let Some(period) = behavior.spin.and_then(checked_milliseconds) {
        let rotation = TimedTransformation::rotation(period, Transformation::default());
        return Some(rotation.with_max_fps(10.0));
    }

    // The scene can fade the sprite. Decorations on the SVG still need the
    // ordinary element opacity so they fade with it.
    if refinement.background.is_some()
        || refinement.border_color.is_some()
        || refinement.box_shadow.is_some()
    {
        return None;
    }
    let index = behavior
        .loops
        .iter()
        .position(|animation| animation.property == MotionProperty::Opacity)?;
    let fade = &behavior.loops[index];
    if !(0.0..=1.0).contains(&fade.from) || !(0.0..=1.0).contains(&fade.to) {
        return None;
    }

    let easing = match fade.easing.as_str() {
        "linear" => Easing::Linear,
        "ease-in" => Easing::EaseInCubic,
        "ease-out" => Easing::EaseOutCubic,
        _ => Easing::EaseInOutCubic,
    };
    let animation = TimedTransformation::new(checked_milliseconds(fade.period)?)
        .from(Transformation::alpha(fade.from))
        .to(Transformation::alpha(fade.to))
        .with_alpha_easing(easing)
        .alternate()
        .with_max_fps(30.0);
    refinement.opacity = None;
    behavior.loops.remove(index);
    Some(animation)
}

/// Draws the view being rendered again after `delay`, once, however many of
/// its elements ask.
fn wake_view_after(delay: Duration, window: &Window, cx: &mut App) {
    if checking() {
        return;
    }
    let view = window.current_view();
    let now = std::time::Instant::now();
    let Some(at) = now.checked_add(delay) else {
        return;
    };
    let schedule = LOOP_WAKES.with(|wakes| {
        let mut wakes = wakes.borrow_mut();
        match wakes.get(&view) {
            Some(pending) if *pending > now && *pending <= at => false,
            _ => {
                wakes.insert(view, at);
                true
            }
        }
    });
    if !schedule {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(delay).await;
        LOOP_WAKES.with(|wakes| {
            let mut wakes = wakes.borrow_mut();
            if wakes.get(&view) == Some(&at) {
                wakes.remove(&view);
            }
        });
        cx.update(|cx| cx.notify(view));
    })
    .detach();
}

/// Applies `loop`s to the refinement; with `frames`, returns the frames and
/// which one shows now.
pub(in crate::materialize) fn apply_loops<'a>(
    behavior: &'a Behavior,
    refinement: &mut StyleRefinement,
    window: &Window,
    cx: &mut App,
) -> Option<(usize, &'a [String])> {
    if behavior.frames.is_none() && behavior.loops.is_empty() {
        return None;
    }
    let now = loop_clock_ms();
    let mut next = f64::INFINITY;
    let text = behavior.frames.as_ref().map(|(ms, list)| {
        let step = (now / ms).floor();
        next = next.min((step + 1.0) * ms - now);
        ((step as usize) % list.len(), list.as_slice())
    });
    for l in &behavior.loops {
        let phase = (now % l.period) / l.period;
        let x = if phase < 0.5 {
            phase * 2.0
        } else {
            2.0 - phase * 2.0
        } as f32;
        let eased = match l.easing.as_str() {
            "linear" => x,
            "ease-in" => ease_in_cubic(x),
            "ease-out" => ease_out_cubic(x),
            _ => ease_in_out_cubic(x),
        };
        let value = l.from + (l.to - l.from) * eased;
        match l.property {
            MotionProperty::Opacity => refinement.opacity = Some(value.clamp(0.0, 1.0)),
            MotionProperty::Width => refinement.size.width = Some(gpui::px(value).into()),
            MotionProperty::Height => refinement.size.height = Some(gpui::px(value).into()),
            MotionProperty::Left => refinement.inset.left = Some(gpui::px(value).into()),
            MotionProperty::Top => refinement.inset.top = Some(gpui::px(value).into()),
        }
        next = next.min(1000.0 / 30.0);
    }
    if let Some(delay) = checked_milliseconds(next.max(1.0)) {
        wake_view_after(delay, window, cx);
    }
    text
}
