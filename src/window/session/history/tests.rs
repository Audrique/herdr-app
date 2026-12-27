use super::*;
use crate::layout::{Axis, Content, Node};
fn setup() -> (Model, History) {
    let mut m = Model::default();
    m.add_space("s", "", "/", Tab::new("a", "", "p", "t1"));
    (m, History::default())
}
fn capture(h: &mut History, m: &mut Model, action: &str, change: impl FnOnce(&mut Model)) {
    let old = m.space("s").unwrap().clone();
    change(m);
    h.record(action, old, m, Some("a"), &TerminalRecords::new());
}
fn last(h: &History) -> Box<Layout> {
    let Undo::Layout(layout) = h.get(h.serial).unwrap() else {
        panic!()
    };
    layout
}
#[test]
fn bounded_newest_first_and_no_replay() {
    let (mut m, mut h) = setup();
    capture(&mut h, &mut m, "tab.rename", |_| {});
    assert_eq!(h.rows(|_| true), json!([]));
    for i in 0..=LIMIT {
        capture(&mut h, &mut m, "tab.rename", |m| {
            m.tab_mut("a").unwrap().name = i.to_string()
        });
    }
    assert_eq!(h.entries.len(), LIMIT);
    assert_eq!(h.rows(|_| true)[0]["id"], LIMIT + 1);
    assert!(h.get(1).is_err());
    h.done(h.serial);
    assert!(h.get(h.serial).is_err());
    h.reset();
    h.push("event".into(), None);
    assert_eq!(h.serial, LIMIT as u64 + 2);
}
#[test]
fn undo_targets_the_recorded_tab_and_rejects_newer_edits() {
    let (mut m, mut h) = setup();
    capture(&mut h, &mut m, "tab.rename", |m| {
        m.tab_mut("a").unwrap().name = "new".into()
    });
    m.add_tab("s", Tab::new("b", "other", "q", "t2"));
    m.tab_mut("a").unwrap().name = "conflict".into();
    assert!(last(&h).restore(&mut m).is_err());
    m.tab_mut("a").unwrap().name = "new".into();
    last(&h).restore(&mut m).unwrap();
    assert_eq!(m.tab("a").unwrap().name, "");
    assert_eq!(m.active_tab().unwrap().name, "other");
    capture(&mut h, &mut m, "tab.move", |m| {
        m.move_tab("a", 2);
    });
    last(&h).restore(&mut m).unwrap();
    assert_eq!(order(m.space("s").unwrap()), ["a", "b"]);
}
#[test]
fn undo_keeps_navigation_inside_a_zoomed_tab() {
    let (mut m, mut h) = setup();
    m.split("p", Axis::Row, "q", "t2");
    assert!(m.toggle_zoom("p"));
    capture(&mut h, &mut m, "tab.rename", |m| {
        m.tab_mut("a").unwrap().name = "new".into();
    });
    m.focus_pane("q");
    last(&h).restore(&mut m).unwrap();
    let restored = m.active_tab().unwrap();
    assert_eq!(restored.name, "");
    assert_eq!(restored.shown().id, "q");
    assert_eq!(restored.focused_pane(), Some("q"));
}

#[test]
fn undo_mod_close_and_creation_never_replaces_added_work() {
    let (mut m, mut h) = setup();
    let block = Node::block(
        "view",
        Content::Mod {
            name: "demo".into(),
            props: json!({"x":1}),
        },
    );
    capture(&mut h, &mut m, "tab.new", |m| {
        m.add_tab("s", Tab::with_pane("b", "demo", block));
    });
    let create = last(&h);
    assert!(create.warning.is_some());
    capture(&mut h, &mut m, "tab.close", |m| {
        m.remove_tab("b");
    });
    last(&h).restore(&mut m).unwrap();
    assert_eq!(m.tab("b").unwrap().name, "demo");
    m.split("view", Axis::Row, "q", "t2");
    assert!(create.restore(&mut m).is_err());
    assert_eq!(m.pane_of("t2").as_deref(), Some("q"));
    capture(&mut h, &mut m, "pane.close", |m| {
        m.remove_pane("q");
    });
    assert!(h.get(h.serial).is_err());
}
#[test]
fn live_placement_requires_confirmation_identity_and_labels() {
    let (mut m, mut h) = setup();
    capture(&mut h, &mut m, "pane.split", |m| {
        m.split("p", Axis::Column, "q", "t2");
    });
    let mut live = json!({"state":"live","created_ms":41,"keep":true,"labels":{"herdr.space":"s","herdr.tab":"a"}});
    assert!(!last(&h).matches_core(&live));
    h.observe(&TerminalRecords::from_iter([("t2".into(), live.clone())]));
    let create = last(&h);
    assert!(create.warning.is_some() && create.matches_core(&live));
    live["labels"]["herdr.tab"] = json!("other");
    assert!(!create.matches_core(&live));
    capture(&mut h, &mut m, "terminal.park", |m| {
        m.remove_pane("q");
    });
    let park = last(&h);
    assert!(!park.placement.as_ref().unwrap().park);
    park.restore(&mut m).unwrap();
    assert_eq!(m.pane_of("t2").as_deref(), Some("q"));
    create.restore(&mut m).unwrap();
    assert_eq!(m.all_addresses(), ["t1"]);
}
#[test]
fn agent_undo_refuses_renames_restarts_and_finished_agents() {
    let change = Label {
        address: "t".into(),
        created: 9,
        key: "name",
        before: "".into(),
        after: "dev".into(),
    };
    let mut r = json!({"created_ms":9,"state":"live","labels":{"name":"dev"}});
    assert!(change.matches(&r));
    r["labels"]["name"] = json!("other");
    assert!(!change.matches(&r));
    r["labels"]["name"] = json!("dev");
    r["created_ms"] = json!(10);
    assert!(!change.matches(&r));
    r["created_ms"] = json!(9);
    r["state"] = json!("finished");
    assert!(!change.matches(&r));
}
