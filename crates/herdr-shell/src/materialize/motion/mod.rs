pub(super) mod timeline;

use crate::materialize::element_id;
use crate::view::spec::{
    Component, SpecId,
    motion::{Curve, Motion, MotionProperty},
};
use gpui::{AbsoluteLength, App, DefiniteLength, Length, SharedString, StyleRefinement, Window};
use gpui_base::animation::{ease_in_cubic, ease_in_out_cubic, ease_out_cubic};
use gpui_base::motion::{Spring, Transition, spring, transition};
use smallvec::SmallVec;

fn easing(curve: Curve) -> fn(f32) -> f32 {
    match curve {
        Curve::Linear => |value| value,
        Curve::EaseIn => ease_in_cubic,
        Curve::EaseOut => ease_out_cubic,
        Curve::EaseInOut => ease_in_out_cubic,
    }
}

/// Resolves the identity used by native retained motion.
///
/// Controls and retained inputs already carry an identity that survives tree
/// reordering. Falling back to the snapshot position for them would make the
/// visual track jump to another control whenever a conditional sibling shifts
/// its `SpecId`.
pub(super) fn motion_element_id(
    id: SpecId,
    key: Option<SharedString>,
    component: &Component,
) -> gpui::ElementId {
    match component {
        Component::Button(id)
        | Component::Link(id, _)
        | Component::Checkbox(id)
        | Component::Switch(id)
        | Component::Tabs(id)
        | Component::Tab(id)
        | Component::Progress(id)
        | Component::Radio(id)
        | Component::Toggle(id)
        | Component::RadioGroup(id)
        | Component::ToggleGroup(id)
        | Component::Popover(id)
        | Component::HoverCard(id)
        | Component::Popup(id)
        | Component::Select(id)
        | Component::Combobox(id)
        | Component::DatePicker(id, _)
        | Component::Table(id)
        | Component::TableHeader(id)
        | Component::TableBody(id)
        | Component::TableCaption(id)
        | Component::TableRow(id, _)
        | Component::TableHead(id, _)
        | Component::TableCell(id, _)
        | Component::Resizable(id, _)
        | Component::Scrollbar(id) => gpui::ElementId::Name(id.clone().into()),
        // A paired scrollbar and its list use the same persistent identity.
        Component::List(spec) => gpui::ElementId::Name(spec.id.clone()),
        // One state, four parts, so the handle alone would give all four the
        // same motion channel. `SliderThumb` is left out on purpose: a range
        // slider has two of them on one state, so the thumb keeps the script's
        // `id(...)` and falls through to the address below.
        Component::Slider(handle) => {
            gpui::ElementId::NamedInteger("gpui-shell-slider".into(), *handle)
        }
        Component::SliderTrack(handle) => {
            gpui::ElementId::NamedInteger("gpui-shell-slider-track".into(), *handle)
        }
        Component::SliderIndicator(handle) => {
            gpui::ElementId::NamedInteger("gpui-shell-slider-indicator".into(), *handle)
        }
        Component::Input(handle) => {
            gpui::ElementId::NamedInteger("gpui-shell-input".into(), *handle)
        }
        Component::Textarea(handle) => {
            gpui::ElementId::NamedInteger("gpui-shell-textarea".into(), *handle)
        }
        Component::Editor(handle) => {
            gpui::ElementId::NamedInteger("gpui-shell-editor".into(), *handle)
        }
        Component::NumberInput(handle) => {
            gpui::ElementId::NamedInteger("gpui-shell-number-input".into(), *handle)
        }
        Component::OtpInput(handle) => {
            gpui::ElementId::NamedInteger("gpui-shell-otp-input".into(), *handle)
        }
        _ => element_id(id, key),
    }
}

pub(super) fn set_motion(motions: &mut SmallVec<[Motion; 2]>, motion: Motion) {
    if let Some(existing) = motions
        .iter_mut()
        .find(|existing| existing.property() == motion.property())
    {
        *existing = motion;
    } else {
        motions.push(motion);
    }
}

pub(super) fn apply_motion(
    identity: gpui::ElementId,
    motions: &[Motion],
    refinement: &mut StyleRefinement,
    window: &mut Window,
    cx: &mut App,
) {
    for motion in motions {
        let channel = motion.property().channel();
        match motion.property() {
            MotionProperty::Opacity => {
                if let Some(target) = refinement.opacity {
                    refinement.opacity = Some(sample_motion(
                        identity.clone(),
                        channel,
                        target,
                        motion,
                        window,
                        cx,
                    ));
                }
            }
            MotionProperty::Width => animate_length(
                &mut refinement.size.width,
                identity.clone(),
                channel,
                motion,
                window,
                cx,
            ),
            MotionProperty::Height => animate_length(
                &mut refinement.size.height,
                identity.clone(),
                channel,
                motion,
                window,
                cx,
            ),
            MotionProperty::Left => animate_length(
                &mut refinement.inset.left,
                identity.clone(),
                channel,
                motion,
                window,
                cx,
            ),
            MotionProperty::Top => animate_length(
                &mut refinement.inset.top,
                identity.clone(),
                channel,
                motion,
                window,
                cx,
            ),
        }
    }
}

fn animate_length(
    target: &mut Option<Length>,
    identity: gpui::ElementId,
    channel: &'static str,
    policy: &Motion,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(Length::Definite(DefiniteLength::Absolute(AbsoluteLength::Pixels(pixels)))) = *target
    else {
        return;
    };
    let sampled = sample_motion(identity, channel, pixels, policy, window, cx);
    *target = Some(sampled.into());
}

fn sample_motion<T>(
    identity: gpui::ElementId,
    channel: &'static str,
    target: T,
    policy: &Motion,
    window: &mut Window,
    cx: &mut App,
) -> T
where
    T: gpui_base::motion::Interpolate + PartialEq + gpui::SpringTarget<Output = T>,
{
    match policy {
        Motion::Transition {
            duration,
            delay,
            easing: curve,
            ..
        } => transition(
            (identity, channel),
            target,
            Transition::new(*duration)
                .delay(*delay)
                .ease(easing(*curve)),
            window,
            cx,
        ),
        Motion::Spring {
            response,
            damping,
            epsilon,
            ..
        } => spring(
            (identity, channel),
            target,
            Spring::new(*response)
                .with_damping(*damping)
                .with_epsilon(*epsilon),
            window,
            cx,
        ),
    }
}
