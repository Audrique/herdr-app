use crate::window::tests::*;

#[test]
fn early_launch_failures_show_exit_code_and_last_output_lines() {
    let mut record = serde_json::json!({"reason":"exited", "exit_code":127, "created_ms":1000, "finished_ms":3000});
    assert_eq!(
        crate::window::session::terminals::launch_failure(
            &record,
            "old\none\ntwo\nthree\nfour\nfive\n\n"
        )
        .as_deref(),
        Some("Exit code 127\none\ntwo\nthree\nfour\nfive")
    );
    assert_eq!(
        crate::window::session::terminals::launch_failure(&record, "").as_deref(),
        Some("Exit code 127")
    );
    record["exit_code"] = 0.into();
    assert!(crate::window::session::terminals::launch_failure(&record, "").is_none());
    record["exit_code"] = 1.into();
    record["finished_ms"] = 3001.into();
    assert!(crate::window::session::terminals::launch_failure(&record, "").is_none());
    record["finished_ms"] = 999.into();
    assert!(crate::window::session::terminals::launch_failure(&record, "").is_none());
    record["finished_ms"] = 2000.into();
    record["reason"] = "killed".into();
    assert!(crate::window::session::terminals::launch_failure(&record, "").is_none());
    assert!(
        crate::window::session::terminals::launch_failure(&serde_json::Value::Null, "").is_none()
    );
}

#[gpui::test]
fn only_the_launching_view_claims_terminal_size_once(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "unused",
        "",
        json!({"id":"test","type":"row","children":[]}),
    );
    let (send, requests) = std::sync::mpsc::channel();
    let mut channel = 0;
    let mut addresses = ["t1", "t2"].into_iter();
    let mut core = crate::core::with_test_rpc(move |request| {
        Some(Ok(match request["method"].as_str() {
            Some("terminal.run") => json!({"address":addresses.next().unwrap()}),
            Some("terminal.attach") => {
                send.send(request["params"].clone()).unwrap();
                channel += 1;
                json!({"channel":channel,"size_control":true})
            }
            _ => json!({}),
        }))
    });
    std::sync::Arc::get_mut(&mut core).unwrap().hello = json!({"features":["size_control"]});
    let pane = view.update_in(cx, |this, window, cx| {
        this.core = core;
        this.documents.entry(String::new()).or_default().available = true;
        let mut launch = this.prepare_space(
            "one",
            None,
            crate::window::session::launch::TabSpec {
                focus: true,
                ..Default::default()
            },
            window,
        );
        launch.size = Some((93, 27));
        let pane = launch.pane.clone();
        this.start_launch(launch, "space.new", None, None, window, cx);
        pane
    });
    cx.run_until_parked();
    assert!(requests.try_recv().is_err());
    view.update_in(cx, |this, _, cx| {
        this.terms[&pane]
            .view
            .read(cx)
            .fit(107, 32, gpui::size(gpui::px(8.), gpui::px(18.)), 1.);
    });
    cx.run_until_parked();
    let first = requests.try_recv().unwrap();
    assert_eq!(first["resumed"], false);
    assert_eq!(first["cols"], 107);
    assert_eq!(first["rows"], 32);
    view.update_in(cx, |this, _, cx| {
        this.terms[&pane]
            .view
            .update(cx, |v, cx| v.reattach(this.core.clone(), cx));
    });
    cx.run_until_parked();
    assert_eq!(requests.try_recv().unwrap()["resumed"], true);

    // The same sync restores an old pane and creates an unpainted tab.
    view.update_in(cx, |this, window, cx| {
        this.terms.remove(&pane);
        this.inventory.live.insert(
            "t1".into(),
            json!({"labels":{"herdr.launch":pane},"cols":85,"rows":25}),
        );
        let mut launch = this
            .prepare_tab(
                None,
                crate::window::session::launch::TabSpec {
                    name: "two",
                    ..Default::default()
                },
                window,
            )
            .unwrap();
        launch.size = Some((93, 27));
        this.start_launch(launch, "tab.new", None, None, window, cx);
    });
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(100));
    cx.run_until_parked();
    let attached: Vec<_> = requests.try_iter().collect();
    assert_eq!(attached.len(), 2);
    for (address, resumed, cols, rows) in [("t1", true, 85, 25), ("t2", false, 93, 27)] {
        let request = attached.iter().find(|r| r["terminal"] == address).unwrap();
        assert_eq!(request["resumed"], resumed);
        assert_eq!(request["cols"], cols);
        assert_eq!(request["rows"], rows);
    }
}

#[gpui::test]
fn terminal_launch_completes_without_holding_up_the_window(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "unused",
        "",
        json!({"id":"test","type":"row","children":[]}),
    );
    let core = crate::core::with_test_rpc(|request| {
        if request["method"] != "terminal.run" {
            return Some(Ok(json!({})));
        }
        match request
            .pointer("/params/argv/0")
            .and_then(serde_json::Value::as_str)
        {
            Some("split") => Some(Ok(json!({"address":"t-split"}))),
            Some("stale") => Some(Ok(json!({"address":"t-stale"}))),
            Some("timeout") => Some(Err(
                json!({"kind":"unavailable","message":"no reply from core"}),
            )),
            _ => Some(Err(
                json!({"kind":"spawn_failed","message":"program refused to start"}),
            )),
        }
    });
    let launch = |this: &mut crate::window::AppWindow,
                  name: &str,
                  args,
                  window: &mut gpui::Window,
                  cx: &mut gpui::Context<crate::window::AppWindow>| {
        let (reply, result) = std::sync::mpsc::channel();
        this.handle_request(
            crate::mods::Request::Control {
                cmd: json!({"do":name,"args":args}),
                reply,
            },
            window,
            cx,
        );
        assert!(matches!(
            result.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        ));
        result
    };
    let split =
        view.update_in(cx, |this, window, cx| {
            this.core = core;
            this.documents.entry(String::new()).or_default().available = true;
            this.model
                .add_space("s1", "one", "", crate::model::Tab::new("a", "", "pa", "ta"));
            this.model
                .add_space("s2", "two", "", crate::model::Tab::new("b", "", "pb", "tb"));
            this.run_as("space.select", json!({"id":"s1"}), false, window, cx);
            let result = launch(
                this,
                "pane.split",
                json!({"direction":"right","argv":["split"]}),
                window,
                cx,
            );
            let pending = this.launches.pending.iter().next().unwrap();
            this.inventory.live.insert("t-split".into(), json!({
            "state":"live", "labels":{"herdr.space":"s1","herdr.tab":"a","herdr.launch":pending}
        }));
            this.reconcile(window, cx);
            assert!(
                !this.inventory.checking_adoptions.contains(""),
                "the new terminal is owned by its pending launch"
            );
            // Away and back still counts as newer navigation.
            for id in ["s2", "s1"] {
                assert_eq!(
                    this.run_as("space.select", json!({"id":id}), false, window, cx),
                    json!({"ok":true})
                );
            }
            result
        });
    cx.run_until_parked();
    let split = split.try_recv().unwrap();
    assert_eq!(split["terminal"], "t-split");
    let stale = view.update_in(cx, |this, window, cx| {
        this.reconcile(window, cx);
        assert_eq!(this.model.tab("a").unwrap().root.panes().len(), 2);
        assert_eq!(this.model.focused_pane().as_deref(), Some("pa"));
        assert!(this.launches.pending.is_empty());
        let result = launch(
            this,
            "pane.split",
            json!({"pane":"pa","direction":"down","argv":["stale"]}),
            window,
            cx,
        );
        this.model.remove_pane("pa");
        result
    });
    cx.run_until_parked();
    assert_eq!(
        stale.try_recv().unwrap()["error"],
        "the target pane changed during launch"
    );

    for (program, error) in [
        ("error", "program refused to start"),
        ("timeout", "no reply from core"),
    ] {
        let reply = view.update_in(cx, |this, window, cx| {
            launch(
                this,
                "pane.split",
                json!({"direction":"right","argv":[program]}),
                window,
                cx,
            )
        });
        cx.run_until_parked();
        let reply = reply.try_recv().unwrap();
        assert!(reply["error"].as_str().unwrap().contains(error), "{reply}");
        view.update_in(cx, |this, _, _| {
            assert!(this.launches.pending.is_empty());
            assert_eq!(this.model.spaces.len(), 2);
            assert!(this.model.pane_of("t-stale").is_none());
        });
    }
    view.update_in(cx, |this, window, cx| {
        this.run("terminal.open", json!({"argv":["error"]}), window, cx);
    });
    cx.run_until_parked();
    view.update_in(cx, |this, _, _| {
        assert!(
            this.overlays
                .iter()
                .any(|overlay| overlay.kind == crate::window::OverlayKind::Toast)
        );
    });

    // The replacement Core can reuse the same terminal address. A late
    // reply may be cleaned up only on the connection that started it.
    let (killed, observed) = std::sync::mpsc::channel();
    let connection = |label: &'static str| {
        let killed = killed.clone();
        crate::core::with_test_rpc(move |request| {
            if request["method"] == "terminal.run" {
                return Some(Ok(json!({"address":"t-reused"})));
            }
            if request["method"] == "terminal.kill" {
                killed
                    .send((label, request["params"]["terminal"].clone()))
                    .unwrap();
            }
            Some(Ok(json!({})))
        })
    };
    let stale_reply = view.update_in(cx, |this, window, cx| {
        this.core = connection("origin");
        let result = launch(
            this,
            "pane.split",
            json!({"direction":"right","argv":["split"]}),
            window,
            cx,
        );
        this.reconnected(connection("replacement"), cx);
        result
    });
    cx.run_until_parked();
    assert_eq!(
        stale_reply.try_recv().unwrap()["error"],
        "the core connection changed during launch"
    );
    assert_eq!(
        observed.try_iter().collect::<Vec<_>>(),
        [("origin", json!("t-reused"))]
    );
    view.update_in(cx, |this, _, ctx| {
        assert!(this.launches.pending.is_empty());
        assert!(!this.terminal_changes.closing.contains_key("t-reused"));

        this.kill_terminals(vec!["t-close".into()], None, ctx);
        this.reconnected(connection("next"), ctx);
        assert!(this.terminal_changes.closing.is_empty());
        this.terminal_changes
            .closing
            .insert("t-close".into(), false);
    });
    cx.run_until_parked();
    view.update_in(cx, |this, _, _| {
        assert_eq!(this.terminal_changes.closing.get("t-close"), Some(&false));
    });
}
