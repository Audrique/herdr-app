use crate::materialize::{Behavior, checking};
use crate::runtime::value::checked_milliseconds;
use crate::view::spec::motion::{Curve, MotionProperty};
use gpui::{App, StyleRefinement, Window};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Shared phase for loops that sample their values during materialization.
fn loop_clock_ms() -> f64 {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

#[derive(Default)]
struct Wakes(HashMap<gpui::EntityId, Wake>);
impl gpui::Global for Wakes {}

struct Wake {
    at: Instant,
    _task: gpui::Task<()>,
}

pub(in crate::materialize) fn svg_animation(
    behavior: &mut Behavior,
    refinement: &mut StyleRefinement,
) -> Option<gpui::TimedTransformation> {
    use gpui::{Easing, TimedTransformation, Transformation};

    if checking() {
        return None;
    }
    if let Some(period) = behavior.spin {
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

    let easing = match fade.easing {
        Curve::Linear => Easing::Linear,
        Curve::EaseIn => Easing::EaseInCubic,
        Curve::EaseOut => Easing::EaseOutCubic,
        Curve::EaseInOut => Easing::EaseInOutCubic,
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
fn wake_view_after(delay: Duration, view: gpui::EntityId, cx: &mut App) {
    if checking() {
        return;
    }
    let Some(at) = Instant::now().checked_add(delay) else {
        return;
    };
    if cx
        .default_global::<Wakes>()
        .0
        .get(&view)
        .is_some_and(|pending| pending.at <= at)
    {
        return;
    }
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(delay).await;
        cx.update(|app| {
            app.global_mut::<Wakes>().0.remove(&view);
            app.notify(view);
        });
    });
    // Replacing a later timer drops its task, so it cannot redraw the view twice.
    cx.global_mut::<Wakes>()
        .0
        .insert(view, Wake { at, _task: task });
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
        ((step as usize) % list.len(), list.as_ref())
    });
    for l in &behavior.loops {
        let phase = (now % l.period) / l.period;
        let x = if phase < 0.5 {
            phase * 2.0
        } else {
            2.0 - phase * 2.0
        } as f32;
        let eased = super::easing(l.easing)(x);
        // Opposite finite endpoints can overflow a single-precision subtraction.
        let from = f64::from(l.from);
        let value = (from + (f64::from(l.to) - from) * f64::from(eased)) as f32;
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
        wake_view_after(delay, window.current_view(), cx);
    }
    text
}

#[gpui::test]
fn each_app_wakes_its_own_view_once_at_the_earliest_deadline(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext;
    use std::{cell::Cell, rc::Rc};
    let other = cx.new_app();
    let observe = |app: &mut App| {
        let entity = app.new(|_| ());
        let count = Rc::new(Cell::new(0));
        let calls = count.clone();
        let observer = app.observe(&entity, move |_, _| calls.set(calls.get() + 1));
        (entity, count, observer)
    };
    let (a, first, _a) = cx.update(observe);
    let (b, second, _b) = other.update(observe);
    assert_eq!(a.entity_id(), b.entity_id());
    let slow = Duration::from_secs(60);
    cx.update(|app| {
        wake_view_after(slow, a.entity_id(), app);
        wake_view_after(Duration::from_secs(10), a.entity_id(), app);
    });
    other.update(|app| wake_view_after(slow, b.entity_id(), app));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(11));
    cx.run_until_parked();
    assert_eq!((first.get(), second.get()), (1, 0));
    cx.executor().advance_clock(slow);
    cx.run_until_parked();
    assert_eq!((first.get(), second.get()), (1, 1));
}
