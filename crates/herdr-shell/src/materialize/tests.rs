use crate::materialize::{ANCHOR_NAMES, anchor_from_name};

use crate::materialize::Behavior;
use crate::materialize::interaction::focus::{with_aria, with_gpui_focus};
use crate::materialize::interaction::should_dispatch_hover;
use crate::materialize::motion::{
    Motion, MotionPolicy, MotionProperty, motion_element_id, set_motion,
};
use crate::materialize::operations::apply_behavior;
use crate::materialize::slots::materializes_slots;
use crate::runtime::value::Bridged;
use crate::view::spec::Component;
use gpui::{Bounds, InteractiveElement, div};
use smallvec::SmallVec;
use std::time::Duration;

#[test]
fn a_stale_hover_exit_is_suppressed_but_a_real_exit_is_dispatched() {
    use gpui::{point, px};

    let bounds = Bounds::from_corners(point(px(10.), px(20.)), point(px(110.), px(100.)));

    assert!(
        !should_dispatch_hover(false, Some(bounds), point(px(50.), px(60.))),
        "an outgoing snapshot must not clear hover while the pointer remains in its box"
    );
    assert!(
        should_dispatch_hover(false, Some(bounds), point(px(120.), px(60.))),
        "moving outside the box is a real hover exit"
    );
    assert!(
        should_dispatch_hover(true, Some(bounds), point(px(50.), px(60.))),
        "hover entries remain dispatchable"
    );
}

#[test]
fn a_closed_collapsible_does_not_materialize_its_content_slot() {
    let mut behavior = Behavior::default();
    assert!(!materializes_slots(&Component::Collapsible, &behavior));

    behavior.open = Some(true);
    assert!(materializes_slots(&Component::Collapsible, &behavior));
    assert!(materializes_slots(&Component::Div, &Behavior::default()));
}

#[test]
fn control_motion_uses_the_constructor_identity_instead_of_spec_position() {
    assert_eq!(
        motion_element_id(41, None, &Component::Button("save".into())),
        gpui::ElementId::Name("save".into())
    );
    assert_eq!(
        motion_element_id(7, None, &Component::Link("authorize".into())),
        gpui::ElementId::Name("authorize".into())
    );
    assert_eq!(
        motion_element_id(99, None, &Component::Checkbox("remember".into())),
        gpui::ElementId::Name("remember".into())
    );
}

#[test]
fn retained_input_motion_uses_its_entity_handle() {
    assert_eq!(
        motion_element_id(41, None, &Component::Input(23)),
        gpui::ElementId::NamedInteger("gpui-shell-input".into(), 23)
    );
}

#[test]
fn the_last_motion_policy_for_a_property_wins() {
    let mut motions = SmallVec::new();
    set_motion(
        &mut motions,
        Motion {
            property: MotionProperty::Left,
            policy: MotionPolicy::Transition {
                duration: Duration::from_millis(100),
                delay: Duration::ZERO,
                easing: "linear".to_owned(),
            },
        },
    );
    set_motion(
        &mut motions,
        Motion {
            property: MotionProperty::Left,
            policy: MotionPolicy::Spring {
                response: Duration::from_millis(300),
                damping: 0.8,
                epsilon: 0.001,
            },
        },
    );

    assert_eq!(motions.len(), 1);
    assert!(matches!(motions[0].policy, MotionPolicy::Spring { .. }));
}

/// The accessibility calls land on the fields GPUI reads them back from.
///
/// Asserted on the concrete element rather than end to end, because
/// `AnyElement` does not forward `a11y_role` or `write_a11y_info` — it
/// captures them while prepainting into a tree a test outside GPUI cannot
/// reach. This is the level base tests its own controls at, and for the
/// same reason.
#[test]
fn accessibility_calls_land_where_gpui_reads_them() {
    use gpui::Element as _;

    let mut behavior = Behavior::default();
    apply_behavior(
        &mut behavior,
        "role",
        &[Bridged::Str("list_box_option".to_owned())],
    );
    apply_behavior(&mut behavior, "aria_selected", &[Bridged::Bool(true)]);
    apply_behavior(&mut behavior, "aria_active_descendant", &[]);

    let element = with_aria(div().id("option"), &behavior);
    assert_eq!(element.a11y_role(), Some(gpui::Role::ListBoxOption));

    let mut node = gpui::accesskit::Node::new(gpui::Role::Unknown);
    element.write_a11y_info(&mut node);
    assert_eq!(node.is_selected(), Some(true));
}

/// A tracked handle carries the tab order, because the element stops
/// carrying it the moment there is a handle to carry it instead.
#[gpui::test]
fn a_tracked_handle_carries_the_tab_order_the_element_would_have(cx: &mut gpui::TestAppContext) {
    let handle = cx.update(|cx| cx.focus_handle());

    let mut behavior = Behavior::default();
    apply_behavior(&mut behavior, "tab_index", &[Bridged::Number(3.0)]);
    let _ = with_gpui_focus(div().id("custom"), &behavior, Some(&handle));
    // Cloning re-reads the window's focus map, which is where the builders
    // write and where the tab order is read from.
    assert_eq!(handle.clone().tab_index, 3);
    assert!(
        handle.clone().tab_stop,
        "a tab index implies a tab stop, as GPUI's own does"
    );

    // And an explicit refusal still wins over that implication.
    let mut behavior = Behavior::default();
    apply_behavior(&mut behavior, "tab_index", &[Bridged::Number(3.0)]);
    apply_behavior(&mut behavior, "tab_stop", &[Bridged::Bool(false)]);
    let _ = with_gpui_focus(div().id("custom"), &behavior, Some(&handle));
    assert!(!handle.clone().tab_stop);
}

/// One written list of anchors serves the parser, the check the prelude
/// makes at the call site and the union in `gpui-kit.d.ts`. A declared name
/// that does not parse is a name a script could type and the runtime would
/// silently drop.
#[test]
fn every_declared_anchor_name_parses_back_to_a_variant() {
    for name in ANCHOR_NAMES {
        assert!(
            anchor_from_name(name).is_some(),
            "`{name}` is declared but does not parse"
        );
    }
    assert_eq!(anchor_from_name("top_left"), Some(gpui::Anchor::TopLeft));
    assert_eq!(
        anchor_from_name("right_center"),
        Some(gpui::Anchor::RightCenter)
    );
    assert_eq!(anchor_from_name("topLeft"), None);
    assert_eq!(anchor_from_name(""), None);
}

/// `open` is three-valued because a popover is uncontrolled until the
/// script says otherwise, and "never said" has to be distinguishable from
/// "said false" for `default_open` to mean anything.
#[test]
fn an_unsaid_open_state_is_not_a_closed_one() {
    let mut behavior = Behavior::default();
    assert_eq!(behavior.open, None);

    apply_behavior(&mut behavior, "open", &[Bridged::Bool(false)]);
    assert_eq!(behavior.open, Some(false));
}

#[test]
fn a_delay_crosses_the_bridge_in_milliseconds() {
    let mut behavior = Behavior::default();
    apply_behavior(&mut behavior, "open_delay", &[Bridged::Number(250.0)]);
    assert_eq!(behavior.open_delay, Some(Duration::from_millis(250)));

    // A negative delay is a number the script computed wrongly, not a
    // request to open before the pointer arrives.
    apply_behavior(&mut behavior, "close_delay", &[Bridged::Number(-5.0)]);
    assert_eq!(behavior.close_delay, Some(Duration::ZERO));
}

#[test]
fn boolean_behaviors_use_javascript_truthiness() {
    for falsy in [
        Bridged::Nil,
        Bridged::Bool(false),
        Bridged::Number(0.0),
        Bridged::Number(f64::NAN),
        Bridged::Str(String::new()),
    ] {
        let mut behavior = Behavior::default();
        apply_behavior(&mut behavior, "disabled", &[falsy]);
        assert!(!behavior.disabled);
    }

    for truthy in [
        Bridged::Bool(true),
        Bridged::Number(1.0),
        Bridged::Str("false".to_owned()),
    ] {
        let mut behavior = Behavior::default();
        apply_behavior(&mut behavior, "disabled", &[truthy]);
        assert!(behavior.disabled);
    }
}
