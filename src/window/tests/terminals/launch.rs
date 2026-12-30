use crate::window::tests::*;

fn launch_window(
    cx: &mut TestAppContext,
) -> (
    gpui::Entity<crate::window::AppWindow>,
    &mut gpui::VisualTestContext,
) {
    open_window(
        cx,
        "unused",
        "",
        serde_json::json!({"id":"test","type":"row","children":[]}),
    )
}

#[gpui::test]
fn only_the_launching_view_claims_terminal_size_once(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = launch_window(cx);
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
        let mut prepared = this
            .prepare_launch("space.new", &json!({"name":"one"}), false, window)
            .unwrap()
            .unwrap();
        let pane = prepared.set_initial_size((93, 27));
        this.start_launch(prepared, "space.new", None, window, cx);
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
        this.seed_terminal(
            json!({"address": "t1", "labels":{"herdr.launch":pane},"cols":85,"rows":25}),
        );
        let mut prepared = this
            .prepare_launch(
                "tab.new",
                &json!({"name":"two","focus":false}),
                false,
                window,
            )
            .unwrap()
            .unwrap();
        prepared.set_initial_size((93, 27));
        this.start_launch(prepared, "tab.new", None, window, cx);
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

fn launch(
    this: &mut crate::window::AppWindow,
    name: &str,
    args: serde_json::Value,
    window: &mut Window,
    cx: &mut Context<crate::window::AppWindow>,
) -> std::sync::mpsc::Receiver<serde_json::Value> {
    use serde_json::json;
    let (reply, result) = std::sync::mpsc::channel();
    this.handle_request(
        crate::mods::Request::Control {
            cmd: json!({"do":name,"args":args}),
            reply: crate::mods::ControlReply::new(reply, std::time::Duration::from_secs(45)),
        },
        window,
        cx,
    );
    assert!(matches!(
        result.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    ));
    result
}

#[gpui::test]
fn a_saved_session_advances_only_after_each_terminal_commits(cx: &mut TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = launch_window(cx);
    for complete in [true, false] {
        let (sent, received) = std::sync::mpsc::channel();
        let core = crate::core::with_test_rpc(move |request| {
            if request["method"] != "terminal.run" {
                return Some(Ok(json!({})));
            }
            let params = &request["params"];
            sent.send((params["argv"].clone(), params["cwd"].clone()))
                .unwrap();
            let program = params["argv"][0].as_str().unwrap();
            let address = if !complete && program == "split" {
                String::new()
            } else {
                format!("{program}-{complete}")
            };
            Some(Ok(json!({"address":address})))
        });
        let folder = crate::workspace::app_dir();
        let reply = view.update_in(cx, |this, window, cx| {
            this.core = core;
            this.documents.entry(String::new()).or_default().available = true;
            launch(
                this,
                "space.new",
                json!({
                    "project": "fixture",
                    "folder": folder,
                    "tabs": [
                        {"name":"one","panes":[["start","a b","$PWD"],["split"]],"split":"down"},
                        {"name":"two","panes":[["last"]]}
                    ]
                }),
                window,
                cx,
            )
        });
        cx.run_until_parked();
        let response = reply.try_recv().unwrap();
        let mut expected = vec![json!(["start", "a b", "$PWD"]), json!(["split"])];
        if complete {
            expected.push(json!(["last"]));
            assert_eq!(response["terminal"], "start-true", "{response}");
        } else {
            assert!(
                response["error"].as_str().is_some_and(
                    |s| s.contains("tab 1, pane 2 failed") && s.contains("Earlier panes")
                ),
                "{response}"
            );
        }
        assert_eq!(
            received.try_iter().collect::<Vec<_>>(),
            expected
                .into_iter()
                .map(|argv| (argv, json!(folder)))
                .collect::<Vec<_>>()
        );
        view.update(cx, |this, _| {
            let space = this.model.active_space().unwrap();
            assert_eq!(space.rest["nix_project"], "fixture");
            assert_eq!(space.tabs.len(), if complete { 2 } else { 1 });
            assert!(this.model.pane_of(&format!("start-{complete}")).is_some());
            assert!(this.model.pane_of("").is_none());
            assert!(this.launches.pending.is_empty());
        });
    }
}

#[gpui::test]
fn terminal_launch_completes_without_holding_up_the_window(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = launch_window(cx);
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
    let split =
        view.update_in(cx, |this, window, cx| {
            this.core = core;
            this.documents.entry(String::new()).or_default().available = true;
            this.model
                .add_space("s1", "one", "", crate::model::Tab::new("a", "", "pa", "ta"));
            this.model
                .add_space("s2", "two", "", crate::model::Tab::new("b", "", "pb", "tb"));
            this.run_as("space.select", json!({"id":"s1"}), false, window, cx);
            let rejected = this.run_as(
                "pane.split", json!({"pane":"a","direction":"right","argv":["split"]}), false, window, cx,
            );
            assert_eq!(rejected["error"], "no pane \"a\"");
            assert!(this.launches.pending.is_empty());
            let result = launch(
                this,
                "pane.split",
                json!({"direction":"right","argv":["split"]}),
                window,
                cx,
            );
            let pending = this.launches.pending.iter().next().unwrap();
            this.seed_terminal(json!({"address": "t-split", "state":"live", "labels":{"herdr.space":"s1","herdr.tab":"a","herdr.launch":pending}}));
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
