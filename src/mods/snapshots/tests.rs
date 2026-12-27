use super::super::finish_shared;
use super::*;

#[test]
fn live_reads_ignore_unread_inputs_and_keep_pending_changes() {
    let mut revisions = HashMap::new();
    let mut list = LiveReads::default();
    let mut chrome = LiveReads::default();
    list.record("agents", &revisions);
    chrome.record("layout", &revisions);
    revisions.insert("terminals".into(), 1);
    assert!(!list.changed(&revisions));
    assert!(!chrome.changed(&revisions));
    revisions.insert("agents".into(), 1);
    // A callback reading the new snapshot must not swallow a pending redraw.
    list.record("agents", &revisions);
    assert!(list.changed(&revisions));
    assert!(!chrome.changed(&revisions));
    assert!(!list.changed(&revisions));
    // Dependencies first read by a child or a callback remain subscribed.
    list.record("focused", &revisions);
    revisions.insert("focused".into(), 1);
    assert!(list.changed(&revisions));
}

#[test]
fn a_shared_value_redraws_only_the_copies_that_read_it() {
    let scratch = crate::test_home();
    let dir = scratch.path();
    let shared_path = dir.join("shared.json");
    std::thread::spawn(move || {
        shared_store::load_fixture(shared_path);
        let (theme, list) = (
            Rc::new(RefCell::new(LiveReads::default())),
            Rc::new(RefCell::new(LiveReads::default())),
        );
        LIVE_READS.with_borrow_mut(|copies| {
            copies.insert(1, Rc::downgrade(&theme));
            copies.insert(2, Rc::downgrade(&list));
        });
        record(&theme, &shared_key("test.theme"));
        record(&list, &shared_key("test.sort"));
        set_shared("test.theme".into(), json!("light"));
        set_shared("test.sort".into(), json!("size"));
        assert!(snapshot_changed(1) && snapshot_changed(2));
        set_shared("test.sort".into(), json!("name"));
        assert!(!snapshot_changed(1), "a key it never read");
        assert!(snapshot_changed(2));
        set_shared("test.sort".into(), json!("name"));
        assert!(!snapshot_changed(2), "the same value is no change");
        set_shared("test.theme".into(), json!("dark"));
        assert!(snapshot_changed(1));
        assert!(!snapshot_changed(2));
        finish_shared();
    })
    .join()
    .unwrap();
}

#[test]
fn focus_refresh_keeps_selection_only_for_the_same_view() {
    std::thread::spawn(|| {
        let selection = json!({"start":{"row":5,"col":2},"end":{"row":1,"col":8}});
        for next in [
            json!({"pane":"p1","terminal":"t2"}),
            json!({"pane":"p2","terminal":"t1"}),
            json!({"pane":"p1","terminal":"t1","shown":"t3"}),
        ] {
            publish_focused(json!({"pane":"p1","terminal":"t1"}));
            publish_focused_selection(selection.clone());
            publish_focused(json!({"pane":"p1","terminal":"t1","cwd":"/work"}));
            SNAPSHOT.with_borrow(|s| assert_eq!(s.focused["selection"], selection));

            publish_focused(next.clone());
            SNAPSHOT.with_borrow(|s| {
                assert_eq!(s.focused["selection"], Value::Null, "{next}");
            });
        }
    })
    .join()
    .unwrap();
}

#[test]
fn selection_snapshots_survive_core_refresh() {
    std::thread::spawn(|| {
        let list = json!([{"address":"t1"}, {"address":"t2"}]);
        publish_terminals(list.clone());
        let selection = json!({"start":{"row":5,"col":2},"end":{"row":1,"col":8}});
        publish_selection("t1", selection.clone());
        publish_terminals(list);
        SNAPSHOT.with_borrow(|s| {
            assert_eq!(s.terminals[0]["selection"], selection);
            assert_eq!(s.terminals[1]["selection"], Value::Null);
        });
        publish_selection("t1", Value::Null);
        SNAPSHOT.with_borrow(|s| assert_eq!(s.terminals[0]["selection"], Value::Null));
    })
    .join()
    .unwrap();
}

#[test]
fn panes_expose_program_background_without_a_window_scope() {
    std::thread::spawn(|| {
        publish_panes(json!([{"pane":"p1"}, {"pane":"p2"}]));
        assert!(publish_pane_program_background(
            "p1",
            Some(crate::terminal::vt::Rgb(24, 87, 149))
        ));
        let panes = SNAPSHOT.with_borrow(panes::describe);
        assert_eq!(
            panes,
            to_host(&json!([
                {"pane":"p1", "program_background":"#185795"},
                {"pane":"p2", "program_background":null},
            ]))
        );
    })
    .join()
    .unwrap();
}

#[test]
fn equal_snapshots_do_not_refresh_readers() {
    std::thread::spawn(|| {
        let reads = Rc::new(RefCell::new(LiveReads::default()));
        LIVE_READS.with_borrow_mut(|copies| {
            copies.insert(1, Rc::downgrade(&reads));
        });
        read(&reads, "agents", |s| &s.agents);
        assert!(!snapshot_changed(1));
        assert!(!publish_agents(json!([])));
        assert!(!snapshot_changed(1));
        assert!(publish_terminals(json!([{"address":"t1"}])));
        assert!(!snapshot_changed(1));
        assert!(publish_agents(json!([{"address":"t1","status":"working"}])));
        assert!(snapshot_changed(1));
        assert!(!snapshot_changed(1));
        assert!(!publish_agents(
            json!([{"address":"t1","status":"working"}])
        ));
        assert!(!snapshot_changed(1));
        drop(reads);
        assert!(!snapshot_changed(1));
    })
    .join()
    .unwrap();
}
