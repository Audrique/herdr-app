use super::super::{finish_shared, request_channel, set_shared};
use super::*;

#[test]
fn live_reads_ignore_unread_inputs_and_keep_pending_changes() {
    let snapshots = Rc::new(Snapshots::default());
    let list = Reads::new(&snapshots);
    let chrome = Reads::new(&snapshots);
    list.record("agents");
    chrome.record("layout");
    snapshots.bump_revision("terminals");
    assert!(!list.changed());
    assert!(!chrome.changed());
    snapshots.bump_revision("agents");
    // A callback reading the new snapshot must not swallow a pending redraw.
    list.record("agents");
    assert!(list.changed());
    assert!(!chrome.changed());
    assert!(!list.changed());
    // Dependencies first read by a child or a callback remain subscribed.
    list.record("focused");
    snapshots.bump_revision("focused");
    assert!(list.changed());
}

#[test]
fn a_shared_value_redraws_only_the_copies_that_read_it() {
    let scratch = crate::test_home();
    let dir = scratch.path();
    let shared_path = dir.join("shared.json");
    std::thread::spawn(move || {
        shared_store::load_fixture(shared_path);
        let a = request_channel(Default::default());
        let b = request_channel(Default::default());
        let theme = Reads::new(&a.host.snapshots);
        let list = Reads::new(&b.host.snapshots);
        theme.record(&shared_key("test.theme"));
        list.record(&shared_key("test.sort"));
        set_shared("test.theme".into(), json!("light"));
        set_shared("test.sort".into(), json!("size"));
        assert!(theme.changed() && list.changed());
        assert_eq!((a.incoming.len(), b.incoming.len()), (2, 2));
        set_shared("test.sort".into(), json!("name"));
        assert!(!theme.changed(), "a key it never read");
        assert!(list.changed());
        set_shared("test.sort".into(), json!("name"));
        assert!(!list.changed(), "the same value is no change");
        set_shared("test.theme".into(), json!("dark"));
        assert!(theme.changed());
        assert!(!list.changed());
        assert_eq!((a.incoming.len(), b.incoming.len()), (4, 4));
        finish_shared();
    })
    .join()
    .unwrap();
}

#[test]
fn focus_refresh_keeps_selection_only_for_the_same_view() {
    let state = Rc::new(Snapshots::default());
    let selection = json!({"start":{"row":5,"col":2},"end":{"row":1,"col":8}});
    for next in [
        json!({"pane":"p1","terminal":"t2"}),
        json!({"pane":"p2","terminal":"t1"}),
        json!({"pane":"p1","terminal":"t1","shown":"t3"}),
    ] {
        state.publish_focused(json!({"pane":"p1","terminal":"t1"}));
        state.publish_focused_selection(selection.clone());
        state.publish_focused(json!({"pane":"p1","terminal":"t1","cwd":"/work"}));
        assert_eq!(state.value.borrow().focused["selection"], selection);

        state.publish_focused(next.clone());
        {
            let s = state.value.borrow();
            assert_eq!(s.focused["selection"], Value::Null, "{next}");
        }
    }
}

#[test]
fn selection_snapshots_survive_core_refresh() {
    let state = Rc::new(Snapshots::default());
    let list = json!([{"address":"t1"}, {"address":"t2"}]);
    state.publish_terminals(list.clone());
    let selection = json!({"start":{"row":5,"col":2},"end":{"row":1,"col":8}});
    state.publish_selection("t1", selection.clone());
    state.publish_terminals(list);
    {
        let s = state.value.borrow();
        assert_eq!(s.terminals[0]["selection"], selection);
        assert_eq!(s.terminals[1]["selection"], Value::Null);
    }
    state.publish_selection("t1", Value::Null);
    assert_eq!(state.value.borrow().terminals[0]["selection"], Value::Null);
}

#[test]
fn panes_expose_program_background_without_a_window_scope() {
    let state = Rc::new(Snapshots::default());
    state.publish_panes(json!([{"pane":"p1"}, {"pane":"p2"}]));
    assert!(
        state.publish_pane_program_background("p1", Some(crate::terminal::vt::Rgb(24, 87, 149)))
    );
    let panes = panes::describe(&state.value.borrow());
    assert_eq!(
        panes,
        to_host(&json!([
            {"pane":"p1", "program_background":"#185795"},
            {"pane":"p2", "program_background":null},
        ]))
    );
}

#[test]
fn equal_snapshots_do_not_refresh_readers() {
    let state = Rc::new(Snapshots::default());
    let reads = Reads::new(&state);
    reads.read("agents", |s| &s.agents);
    assert!(!reads.changed());
    assert!(!state.publish_agents(json!([])));
    assert!(!reads.changed());
    assert!(state.publish_terminals(json!([{"address":"t1"}])));
    assert!(!reads.changed());
    assert!(state.publish_agents(json!([{"address":"t1","status":"working"}])));
    assert!(reads.changed());
    assert!(!reads.changed());
    assert!(!state.publish_agents(json!([{"address":"t1","status":"working"}])));
    assert!(!reads.changed());
}
