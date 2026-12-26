use crate::window::tests::*;

#[test]
fn close_only_walks_hidden_children_on_older_cores() {
    use crate::model::{Model, Tab};
    use crate::window::session::changes::{kill_targets, legacy_terminal_core};
    use serde_json::json;

    let mut model = Model::default();
    model.add_space("s", "", "", Tab::new("tab", "", "pane", "old/t4"));
    let live = [
        ("t2", json!({"parent": "t1", "die_with_parent": false})),
        (
            "old/t2",
            json!({"parent": "old/t1", "die_with_parent": false}),
        ),
        ("old/t3", json!({"parent": "old/t2"})),
        ("old/t4", json!({"parent": "old/t1"})),
        ("old/t5", json!({"parent": "old/t4"})),
        (
            "old/t6",
            json!({"parent": "old/t1", "labels": {"herdr.space": "other"}}),
        ),
        (
            "new/t2",
            json!({"parent": "new/t1", "die_with_parent": false}),
        ),
        (
            "new/t3",
            json!({"parent": "old/t1", "die_with_parent": false}),
        ),
    ]
    .into_iter()
    .map(|(address, record)| (address.to_owned(), record))
    .collect();
    let documents = [("old", "0.1.11"), ("new", "0.1.13")]
        .into_iter()
        .map(|(name, version)| {
            let mut slot = crate::core::sync::Slot::default();
            slot.legacy_child_lifetime = crate::core::legacy_child_lifetime(&json!(version));
            (name.to_owned(), slot)
        })
        .collect();
    let close = |version| {
        let hello = json!({"version": version});
        let roots = ["t1", "old/t1", "new/t1"].map(str::to_owned).to_vec();
        let mut targets = kill_targets(roots, &model, &live, false, |address| {
            legacy_terminal_core(address, &hello, &documents)
        });
        targets.sort();
        targets
    };
    assert_eq!(
        close("hc 0.1.12"),
        ["new/t1", "old/t1", "old/t2", "old/t3", "t1", "t2"]
    );
    assert_eq!(
        close("hc 0.1.13"),
        ["new/t1", "old/t1", "old/t2", "old/t3", "t1"]
    );
    let mut tree = kill_targets(vec!["old/t1".into()], &model, &live, true, |_| true);
    tree.sort();
    assert_eq!(
        tree,
        [
            "new/t3", "old/t1", "old/t2", "old/t3", "old/t4", "old/t5", "old/t6"
        ]
    );
}

#[test]
fn new_spaces_follow_the_persons_active_machine_but_keep_explicit_targets() {
    use serde_json::json;
    let mut model = crate::model::Model::default();
    assert_eq!(
        crate::window::commands::new_space_machine(&json!({}), true, &model),
        None
    );
    model.add_space(
        "remote",
        "",
        "",
        crate::model::Tab::new("tab", "", "pane", "second/t1"),
    );
    model.space_mut("remote").unwrap().machine = Some("second".into());
    for args in [json!({}), json!({"machine": null})] {
        assert_eq!(
            crate::window::commands::new_space_machine(&args, true, &model).as_deref(),
            Some("second")
        );
        assert_eq!(
            crate::window::commands::new_space_machine(&args, false, &model),
            None
        );
    }
    for person in [true, false] {
        assert_eq!(
            crate::window::commands::new_space_machine(
                &json!({"machine": "other"}),
                person,
                &model
            )
            .as_deref(),
            Some("other")
        );
        assert_eq!(
            crate::window::commands::new_space_machine(&json!({"machine": ""}), person, &model),
            None
        );
    }
    model.add_space(
        "local",
        "",
        "",
        crate::model::Tab::new("local-tab", "", "local-pane", "t1"),
    );
    assert_eq!(
        crate::window::commands::new_space_machine(&json!({}), true, &model),
        None
    );
    model.active = Some("remote".into());
    assert_eq!(
        crate::window::commands::new_space_machine(&json!({}), true, &model).as_deref(),
        Some("second")
    );
}

#[gpui::test]
fn layout_terminals_survive_stream_loss_until_confirmed_closed(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "neighbor",
        "",
        json!({
            "id": "root", "type": "row", "children": [
                { "id": "left", "type": "column", "children": [
                    { "id": "terminal", "type": "block", "content": { "terminal": "t1" } }
                ] },
                { "id": "right", "type": "column", "children": [
                    { "id": "neighbor", "type": "block", "content": { "mod": "neighbor" } }
                ] }
            ]
        }),
    );
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            let saved = |this: &mut crate::window::AppWindow| -> crate::layout::Node {
                this.save_layout_changes();
                serde_json::from_str(
                    &std::fs::read_to_string(crate::window::configuration::layouts::layout_path(
                        "test",
                    ))
                    .unwrap(),
                )
                .unwrap()
            };
            let original = this.chrome.clone();
            this.terms["terminal"]
                .view
                .update(cx, |v, _| v.ended = Some("holder_lost".into()));
            this.terminal_ended("terminal", window, cx);
            assert_eq!(this.chrome, original);
            assert_eq!(
                saved(this),
                original,
                "saving while disconnected must retain the slot"
            );
            this.inventory
                .live
                .insert("t1".into(), json!({"pid": 1, "state": "live"}));
            this.tend_terminals(false, window, cx);
            assert!(
                this.terms["terminal"].view.read(cx).ended.is_none(),
                "recovered terminal reattaches"
            );

            let mut closed = original.clone();
            closed.remove_slot("terminal");
            this.terms["terminal"]
                .view
                .update(cx, |v, _| v.ended = Some("exited".into()));
            this.terminal_ended("terminal", window, cx);
            assert_eq!(this.chrome, closed, "exit removes only the slot");
            assert_eq!(saved(this), closed);

            let error = |kind| Err(crate::core::RpcError(json!({"data": {"kind": kind}})).into());
            for (result, stale, removed) in [
                (
                    Ok(json!({"state": "finished", "reason": "holder_lost"})),
                    false,
                    true,
                ),
                (error("not_found"), false, false),
                (error("unavailable"), false, false),
                (
                    Ok(json!({"state": "finished", "reason": "holder_lost"})),
                    true,
                    false,
                ),
                (
                    Ok(json!({"state": "live", "reason": "holder_lost"})),
                    false,
                    false,
                ),
            ] {
                this.chrome = original.clone();
                this.sync_views(window, cx);
                let generation = this.core_generation;
                if stale {
                    this.core_generation += 1;
                }
                this.inventory.checking_closed = true;
                this.checked_closed(
                    generation,
                    vec![("terminal".into(), "t1".into(), result)],
                    window,
                    cx,
                );
                assert!(!this.inventory.checking_closed);
                let expected = if removed { &closed } else { &original };
                assert_eq!(&this.chrome, expected);
                assert_eq!(&saved(this), expected);
            }
        })
    });
}
