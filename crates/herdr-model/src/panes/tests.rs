use super::*;
use crate::{Recent, addresses, layout::Content, tests::model_with_one};
use serde_json::json;

#[test]
fn closing_the_last_pane_closes_tab_then_space_and_remembers_it() {
    let mut m = model_with_one();
    m.add_tab("p1", Tab::new("c2", "docs", "x2", "t2"));
    m.add_space(
        "p2",
        "web",
        "/src/web",
        Tab::new("c3", "deploy", "x3", "t3"),
    );
    assert_eq!(m.active.as_deref(), Some("p2"));
    assert_eq!(m.remove_pane("x3"), (true, true));
    assert_eq!(m.active.as_deref(), Some("p1"));
    assert_eq!(
        m.recent,
        [Recent {
            name: "web".into(),
            folder: "/src/web".into()
        }]
    );
    // A tab closes with its last pane; the space stays while it has another.
    assert_eq!(m.remove_pane("x2"), (true, false));
    assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c1"));
    // Opening it again takes it off the recent list.
    m.add_space("p4", "web", "/src/web", Tab::new("c4", "x", "x4", "t4"));
    assert!(m.recent.is_empty());
}

#[test]
fn a_mod_is_a_pane_beside_terminals() {
    let mut m = model_with_one();
    let viewer = Node::block(
        "x2",
        Content::Mod {
            name: "markdown".into(),
            props: json!({ "file": "README.md" }),
        },
    );
    assert!(m.split_with("x1", Axis::Row, viewer));
    let c = m.tab("c1").unwrap();
    assert_eq!(c.root.panes().len(), 2);
    assert_eq!(c.focused.as_deref(), Some("x2"));
    // It has no terminal: nothing to restart or kill, and the tab survives
    // its terminal pane closing.
    assert_eq!(m.address_of("x2"), None);
    assert_eq!(m.remove_pane("x1"), (false, false));
    assert_eq!(m.tab("c1").unwrap().root.panes().len(), 1);
}

#[test]
fn pane_moves_preserve_terminals_and_focus_for_swap_and_every_edge() {
    use crate::layout::Edge;
    for edge in [
        None,
        Some(Edge::Left),
        Some(Edge::Right),
        Some(Edge::Top),
        Some(Edge::Bottom),
    ] {
        let mut m = model_with_one();
        m.split("x1", Axis::Row, "x2", "t2");
        m.split("x2", Axis::Column, "x3", "t3");
        assert!(m.move_pane("x1", "x3", edge));
        assert_eq!(m.focused_pane().as_deref(), Some("x1"));
        for (pane, address) in [("x1", "t1"), ("x2", "t2"), ("x3", "t3")] {
            assert_eq!(m.address_of(pane).as_deref(), Some(address));
        }
        let root = &m.active_tab().unwrap().root;
        assert_eq!(root.panes().len(), 3);
        if let Some(edge) = edge {
            let parent = root.parent_of("x1").unwrap();
            let expected_axis = if matches!(edge, Edge::Left | Edge::Right) {
                Axis::Row
            } else {
                Axis::Column
            };
            assert_eq!(parent.axis(), Some(expected_axis));
            let ids: Vec<_> = parent.children().iter().map(|n| n.id.as_str()).collect();
            let source = ids.iter().position(|id| *id == "x1").unwrap();
            let target = ids.iter().position(|id| *id == "x3").unwrap();
            assert_eq!(source < target, matches!(edge, Edge::Left | Edge::Top));
            assert_eq!(source.abs_diff(target), 1);
        }
    }
}

#[test]
fn cross_axis_pane_moves_split_equally_not_with_the_old_slot_size() {
    use crate::layout::{Edge, Size};
    for old_size in [
        Some(Size::Weight { weight: 0.5 }),
        Some(Size::Px { px: 200. }),
    ] {
        let mut m = model_with_one();
        m.split("x1", Axis::Row, "x2", "t2");
        m.tab_mut("c1").unwrap().root.find_mut("x2").unwrap().size = old_size;
        assert!(m.move_pane("x2", "x1", Some(Edge::Bottom)));
        let parent = m.active_tab().unwrap().root.parent_of("x2").unwrap();
        assert_eq!(parent.children()[0].size, None);
        assert_eq!(parent.children()[1].size, None);
    }
}

#[test]
fn invalid_pane_moves_leave_the_model_alone() {
    let mut m = model_with_one();
    m.add_tab("p1", Tab::new("c2", "docs", "x2", "t2"));
    let before = format!("{:?}", m.spaces);
    for (source, target) in [
        ("x1", "x1"),
        ("x1", "missing"),
        ("missing", "x1"),
        ("x1", "x2"),
        ("c1", "x1"),
    ] {
        assert!(!m.move_pane(source, target, None));
        assert_eq!(format!("{:?}", m.spaces), before);
    }
}

fn three_panes_and_another_tab() -> Model {
    let mut m = model_with_one();
    m.split("x1", Axis::Row, "x2", "t2");
    m.split("x2", Axis::Row, "x3", "t3");
    m.add_tab("p1", Tab::new("c2", "docs", "x4", "t4"));
    m.select_tab("c1");
    m.focus_pane("x1");
    m
}

fn pane_order(m: &Model, tab: &str) -> Vec<String> {
    m.tab(tab)
        .unwrap()
        .root
        .panes()
        .iter()
        .map(|n| n.id.clone())
        .collect()
}

#[test]
fn swapping_panes_by_id_trades_places_and_keeps_focus_on_the_same_id() {
    let mut m = three_panes_and_another_tab();
    assert_eq!(m.swap_panes("x1", "x3"), Ok(()));
    assert_eq!(pane_order(&m, "c1"), ["x3", "x2", "x1"]);
    assert_eq!(m.focused_pane().as_deref(), Some("x1"));
    assert_eq!(m.address_of("x1").as_deref(), Some("t1"));
    assert_eq!(m.swap_panes("x2", "x3"), Ok(()));
    assert_eq!(pane_order(&m, "c1"), ["x2", "x3", "x1"]);
    assert_eq!(m.focused_pane().as_deref(), Some("x1"));
}

#[test]
fn swapping_panes_by_id_refuses_each_bad_pair_without_changes() {
    let mut m = three_panes_and_another_tab();
    let cases = [
        ("nope", "x2", "no pane \"nope\""),
        ("x1", "nope", "no target pane \"nope\""),
        ("x1", "x1", "pane.swap target is the pane itself"),
        ("x1", "x4", "pane.swap target \"x4\" is in another tab"),
    ];
    for (pane, target, error) in cases {
        assert_eq!(
            m.swap_panes(pane, target),
            Err(error.to_owned()),
            "{pane} {target}"
        );
        assert_eq!(pane_order(&m, "c1"), ["x1", "x2", "x3"], "{pane} {target}");
        assert_eq!(pane_order(&m, "c2"), ["x4"], "{pane} {target}");
        assert_eq!(m.focused_pane().as_deref(), Some("x1"), "{pane} {target}");
    }
}

#[test]
fn closing_a_split_container_cannot_discard_its_terminals() {
    let mut m = model_with_one();
    m.split("x1", Axis::Column, "x2", "t2");
    let group = m.tab("c1").unwrap().root.children()[0].id.clone();
    let layout = m.tab("c1").unwrap().root.clone();
    m.remove_pane(&group);
    assert_eq!(m.all_addresses(), ["t1", "t2"]);
    assert!(!m.split(&group, Axis::Row, "x3", "t3"));
    assert_eq!(m.tab("c1").unwrap().root, layout);
}

#[test]
fn a_terminal_at_the_root_closes_its_tab() {
    let mut m = model_with_one();
    m.tab_mut("c1").unwrap().root = pane("x1", "t1");
    assert_eq!(m.remove_pane("x1"), (true, true));
    assert!(m.spaces.is_empty());
}

#[test]
fn a_container_cannot_take_keyboard_focus_or_zoom() {
    let mut m = three_panes_and_another_tab();
    let container = m.tab("c1").unwrap().root.id.clone();
    let current = m.focused_pane();
    assert!(!m.focus_pane(&container));
    assert!(!m.toggle_zoom(&container));
    assert_eq!(m.focused_pane(), current);
}

#[test]
fn swapping_refuses_a_container_as_pane_or_target() {
    let mut m = three_panes_and_another_tab();
    let container = m.tab("c1").unwrap().root.id.clone();
    assert_eq!(
        m.swap_panes(&container, "x1"),
        Err(format!("no pane {container:?}"))
    );
    assert_eq!(
        m.swap_panes("x1", &container),
        Err(format!("no target pane {container:?}"))
    );
    assert_eq!(pane_order(&m, "c1"), ["x1", "x2", "x3"]);
}

#[test]
fn splits_focus_the_new_pane_and_closing_it_moves_focus() {
    let mut m = model_with_one();
    assert!(m.split("x1", Axis::Row, "x9", "t9"));
    assert_eq!(m.focused_pane().as_deref(), Some("x9"));
    assert_eq!(m.remove_pane("x9"), (false, false));
    assert_eq!(m.focused_pane().as_deref(), Some("x1"));
    // The arrangement keeps the tab's id with one pane left.
    assert_eq!(m.active_tab().unwrap().root.id, "c1");
}

#[test]
fn closing_the_focused_pane_goes_back_to_the_one_before() {
    let mut m = model_with_one();
    m.split("x1", Axis::Row, "x2", "t2");
    m.split("x2", Axis::Row, "x3", "t3");
    // From x2 to x3; closing x3 lands on x2, not on the first pane.
    m.remove_pane("x3");
    assert_eq!(m.focused_pane().as_deref(), Some("x2"));
    // Clicked around: x1, then x2; close x2 and it's x1.
    m.split("x2", Axis::Row, "x4", "t4");
    m.focus_pane("x1");
    m.focus_pane("x4");
    m.remove_pane("x4");
    assert_eq!(m.focused_pane().as_deref(), Some("x1"));
    // The one before is gone too: the next one back that's still there.
    m.split("x2", Axis::Row, "x5", "t5");
    m.focus_pane("x2");
    m.remove_pane("x5");
    m.remove_pane("x2");
    assert_eq!(m.focused_pane().as_deref(), Some("x1"));
}

#[test]
fn focusing_another_pane_in_a_zoomed_tab_moves_the_zoom() {
    let mut m = model_with_one();
    assert!(m.split("x1", Axis::Row, "x2", "t2"));
    assert!(m.toggle_zoom("x2"));
    assert!(m.focus_pane("x1"));
    assert_eq!(m.tab("c1").unwrap().zoomed_pane(), Some("x1"));
    // A tab nobody zoomed stays unzoomed when focus moves.
    assert!(!m.toggle_zoom("x1"));
    assert!(m.focus_pane("x2"));
    assert_eq!(m.tab("c1").unwrap().zoomed_pane(), None);
}

#[test]
fn zooming_a_pane_focuses_it() {
    let mut m = model_with_one();
    // A tab with one pane doesn't zoom.
    assert!(!m.toggle_zoom("x1"));
    assert!(m.split("x1", Axis::Row, "x2", "t2"));
    assert!(m.focus_pane("x2"));
    // Zooming the other pane (its header's button) shows it and gives it the keyboard.
    assert!(m.toggle_zoom("x1"));
    assert_eq!(m.tab("c1").unwrap().zoomed_pane(), Some("x1"));
    assert_eq!(m.focused_pane().as_deref(), Some("x1"));
    assert_eq!(m.tab("c1").unwrap().before, ["x2"]);
    // Unzooming leaves focus where it is.
    assert!(!m.toggle_zoom("x1"));
    assert_eq!(m.tab("c1").unwrap().zoomed_pane(), None);
    assert_eq!(m.focused_pane().as_deref(), Some("x1"));
}

#[test]
fn a_tab_left_with_one_pane_is_not_zoomed() {
    let mut m = model_with_one();
    m.split("x1", Axis::Row, "x2", "t2");
    m.split("x2", Axis::Row, "x3", "t3");
    // A hidden pane closes (its program exits): two are left, x1 stays zoomed.
    assert!(m.toggle_zoom("x1"));
    m.remove_pane("x3");
    assert_eq!(m.tab("c1").unwrap().zoomed_pane(), Some("x1"));
    // The last hidden pane closes: x1 is the tab's only pane, with nothing to unzoom to.
    m.remove_pane("x2");
    assert_eq!(m.tab("c1").unwrap().zoomed_pane(), None);
}

#[test]
fn focus_follows_panes_across_tabs_and_spaces() {
    let mut m = model_with_one();
    m.add_tab("p1", Tab::new("c2", "b", "x2", "t2"));
    assert_eq!(m.focused_pane().as_deref(), Some("x2"));
    m.add_space("p2", "web", "/w", Tab::new("c3", "c", "x3", "t3"));
    assert!(m.focus_pane("x1"));
    assert_eq!(m.active.as_deref(), Some("p1"));
    assert_eq!(m.focused_pane().as_deref(), Some("x1"));
    assert_eq!(
        m.active_tab()
            .map(|c| addresses(c.shown()))
            .unwrap_or_default(),
        ["t1"]
    );
}
