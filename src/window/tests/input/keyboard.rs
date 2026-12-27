use crate::window::tests::*;

#[gpui::test]
fn a_broken_native_file_on_first_launch_preserves_terminal_shortcuts(cx: &mut TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    std::fs::create_dir_all(crate::workspace::app_dir()).unwrap();
    let path = crate::keys::path();
    std::fs::write(&path, "{").unwrap();
    let (_, cx) = open_window(
        cx,
        "fixture",
        "",
        json!({"id":"root","type":"block","content":{"tab":"active"}}),
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), "{");
    assert!(crate::workspace::app_dir().join("keys.error").exists());
    cx.update(|_, cx| {
        let has_search = cx.key_bindings().borrow().bindings().any(|binding| {
            binding
                .action()
                .as_any()
                .downcast_ref::<herdr_shell::action::ShellAction>()
                .is_some_and(|action| action.id() == "terminal.search")
        });
        assert!(has_search, "Find must work while the file is repaired");
    });
}

#[gpui::test]
fn shortcut_guides_follow_their_app_during_partial_live_reloads(cx: &mut TestAppContext) {
    use crate::keys::{Shortcuts, path, source};
    if !in_private_process(&[]) {
        return;
    }
    let home = crate::workspace::app_dir();
    std::fs::create_dir_all(&home).unwrap();
    let other = cx.new_app();
    cx.update(gpui_base::init);
    other.update(gpui_base::init);
    let first = cx.update(Shortcuts::for_app);
    let second = other.update(Shortcuts::for_app);
    let help_action = |app: &Shortcuts| {
        app.listing()
            .iter()
            .find(|(section, key, _)| section == "global" && key == "f11")
            .unwrap()
            .2
            .clone()
    };
    std::fs::write(path(), r#"{"global":{"f11":"app.help"}}"#).unwrap();
    cx.update(|app| first.reload(app, None)).unwrap();
    std::fs::write(path(), r#"{"global":{"f11":"app.settings"}}"#).unwrap();
    other.update(|app| second.reload(app, None)).unwrap();
    assert_eq!(help_action(&first), "app.help");
    assert_eq!(help_action(&second), "app.settings");

    let edit = home.join("keybindings.json");
    let raw = r#"{"widgets":{"unknown":{"submit":["f8"]}},"review":{"next-file":["."]}}"#;
    std::fs::write(&edit, raw).unwrap();
    let error = cx
        .update(|app| first.reload(app, source::read().as_ref()))
        .unwrap_err();
    assert!(error.contains("unknown widget"), "{error}");
    assert_eq!(help_action(&first), "app.help");
    assert_eq!(first.client().unwrap()["text"], raw);
    assert!(second.client().is_none());

    #[cfg(target_os = "linux")]
    {
        std::fs::create_dir_all(crate::workspace::mods_dir().join("nix-whistle")).unwrap();
        std::fs::write(
            edit,
            r#"{"terminal":{"search":["f4"]},"movement":{"type":["f4"]}}"#,
        )
        .unwrap();
        let error = cx
            .update(|app| first.reload(app, source::read().as_ref()))
            .unwrap_err();
        assert!(error.contains("movement.type"), "{error}");
        let client = first.client().unwrap();
        assert!(client.get("text").is_none());
        assert!(
            client["problem"]
                .as_str()
                .unwrap()
                .contains("movement.type")
        );
        assert_eq!(help_action(&first), "app.help");
    }
}

/// A home page in a stack beside the tab: a space made while it shows
/// gets the keyboard once `layout.select` shows the tab again.
#[gpui::test]
fn showing_the_tab_again_gives_its_pane_the_keyboard(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "home",
        "",
        json!({
            "id": "center", "type": "stack", "active": "main", "children": [
                { "id": "main", "type": "block", "content": { "tab": "active" } },
                { "id": "home", "type": "block", "content": { "mod": "home" } }
            ]
        }),
    );
    let select = |child: &str, cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.run(
                    "layout.select",
                    json!({ "stack": "center", "child": child }),
                    window,
                    cx,
                )
            })
        });
        cx.run_until_parked();
    };
    select("home", cx);
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.model.add_space(
                "sp1",
                "",
                "/tmp",
                crate::model::Tab::new("tb1", "", "p1", "t1"),
            );
            this.sync_views(window, cx);
        })
    });
    cx.run_until_parked();
    let pane_focused = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            view.read(cx)
                .pane_focus("p1", cx)
                .unwrap()
                .is_focused(window)
        })
    };
    assert!(
        !pane_focused(cx),
        "hidden, the pane can't hold the keyboard"
    );
    select("main", cx);
    assert!(pane_focused(cx));
}

#[gpui::test]
fn close_keys_dismiss_the_top_dialog_without_closing_the_tab(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "unused",
        "",
        json!({
            "id": "root", "type": "block", "content": { "tab": "active" }
        }),
    );
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.model.add_space(
                "sp1",
                "",
                "/tmp",
                crate::model::Tab::new("tb1", "", "p1", "t1"),
            );
            this.sync_views(window, cx);
            this.open_overlay("bottom".into(), json!({"kind": "dialog"}), window, cx);
            for kind in ["dialog", "popup"] {
                for name in ["tab.close", "pane.close"] {
                    let mut bindings = vec![None, Some(json!({}))];
                    if name == "tab.close" {
                        bindings.extend([
                            Some(json!({"confirmed": true})),
                            Some(json!({"id": null})),
                            Some(json!({"id": null, "confirmed": true})),
                        ]);
                    } else {
                        bindings.push(Some(json!({"pane": null})));
                    }
                    for args in bindings {
                        this.open_overlay("top".into(), json!({"kind": kind}), window, cx);
                        if let Some(args) = args {
                            this.run_key(name, args, window, cx);
                        } else {
                            this.run_action(name, window, cx);
                        }
                        assert!(!this.overlays.iter().any(|o| o.id == "top"));
                        assert!(this.overlays.iter().any(|o| o.id == "bottom"));
                        assert_eq!(this.model.focused_pane().as_deref(), Some("p1"));
                        assert!(this.model.tab("tb1").is_some());
                    }
                }
            }
        })
    });
}

#[gpui::test]
fn a_second_rename_press_closes_the_prompt(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "unused",
        "",
        json!({
            "id": "root", "type": "block", "content": { "tab": "active" }
        }),
    );
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.model.add_space(
                "sp1",
                "",
                "/tmp",
                crate::model::Tab::new("tb1", "", "p1", "t1"),
            );
            this.sync_views(window, cx);
            let prompts = |this: &crate::window::AppWindow| {
                this.overlays.iter().filter(|o| o.id == "rename").count()
            };
            this.run("tab.rename", json!({}), window, cx);
            assert_eq!(prompts(this), 1);
            this.run("tab.rename", json!({}), window, cx);
            assert_eq!(prompts(this), 0, "a second press closes the prompt");
            this.run("tab.rename", json!({}), window, cx);
            assert_eq!(prompts(this), 1, "and a third opens it again");
        })
    });
}

#[gpui::test]
fn agent_select_uses_the_list_order(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "order",
        r#"
        import { View, div } from "gpui-kit";
        import { setAgentOrder } from "herdr";
        export default class Order extends View {
            render() {
                setAgentOrder(["t2", "t1"]);
                return div();
            }
        }
    "#,
        json!({
            "id": "root", "type": "block", "content": { "mod": "order" }
        }),
    );
    cx.update(|_, cx| {
        view.update(cx, |this, _| {
            this.folders.retain(|id, _| id == "order");
            this.model = crate::model::Model::default();
            let mut tab = crate::model::Tab::new("tb1", "", "p1", "t1");
            tab.root.split(
                "p1",
                crate::layout::Axis::Row,
                crate::model::pane("p2", "t2"),
                "split".into(),
            );
            this.model.add_space("sp1", "", "/tmp", tab);
            for (addr, app) in [("t1", "claude"), ("t2", "codex")] {
                this.model.observe_agent(
                    addr,
                    crate::model::AgentReport {
                        word: Some("idle"),
                        app: Some(app),
                        ..Default::default()
                    },
                    false,
                );
            }
        })
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            for (index, pane) in [(1, "p2"), (2, "p1")] {
                let reply =
                    this.run_as("agent.select", json!({ "index": index }), false, window, cx);
                assert!(reply.get("error").is_none(), "{reply}");
                assert_eq!(this.model.focused_pane().as_deref(), Some(pane));
            }
            for index in [json!(0), json!(3), json!(-1), json!(1.5)] {
                let reply =
                    this.run_as("agent.select", json!({ "index": index }), false, window, cx);
                assert!(reply.get("error").is_some(), "{reply}");
                assert_eq!(
                    this.model.focused_pane().as_deref(),
                    Some("p1"),
                    "invalid index {index} leaves focus alone"
                );
            }
        })
    });
}

/// `tab.new {mod, focus: false}` adds the tab at the end of its space,
/// in the shown space or another, and keeps what is shown; without focus the
/// new tab is shown.
#[gpui::test]
fn new_tabs_without_focus_leave_the_shown_tab(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "board",
        "",
        json!({
            "id": "main", "type": "block", "content": { "tab": "active" }
        }),
    );
    let shown = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| {
            view.read_with(cx, |this, _| {
                (
                    this.model.active.clone().unwrap_or_default(),
                    this.model
                        .active_tab()
                        .map(|c| c.id.clone())
                        .unwrap_or_default(),
                )
            })
        })
    };
    let new_tab = |args: serde_json::Value, cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                // No core here: count its layout as read, as a connected core's would be.
                this.documents.entry(String::new()).or_default().available = true;
                this.run_as("tab.new", args, false, window, cx)
            })
        })
    };
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.model.add_space(
                "s1",
                "one",
                "",
                crate::model::Tab::new("a", "a", "pa", "t1"),
            );
            this.model.add_space(
                "s2",
                "two",
                "",
                crate::model::Tab::new("b", "b", "pb", "t2"),
            );
            this.model.select_tab("a");
            this.sync_views(window, cx);
        })
    });
    assert_eq!(shown(cx), ("s1".into(), "a".into()));

    let here = new_tab(json!({ "space": "s1", "mod": "board", "focus": false }), cx);
    assert_eq!(here["space"], "s1", "{here}");
    assert_eq!(shown(cx), ("s1".into(), "a".into()));
    let s1_tabs =
        cx.update(|_, cx| view.read_with(cx, |this, _| this.model.space("s1").unwrap().tabs.len()));
    assert_eq!(s1_tabs, 2);
    let refused = new_tab(
        json!({ "space": "s1", "mod": "board", "focus": "false" }),
        cx,
    );
    assert!(
        refused["error"]
            .as_str()
            .is_some_and(|e| e.contains("true or false")),
        "{refused}"
    );
    let there = new_tab(json!({ "space": "s2", "mod": "board", "focus": false }), cx);
    assert_eq!(there["space"], "s2", "{there}");
    assert_eq!(shown(cx), ("s1".into(), "a".into()));
    let s2_selected = cx.update(|_, cx| {
        view.read_with(cx, |this, _| this.model.space("s2").unwrap().active.clone())
    });
    assert_eq!(
        s2_selected.as_deref(),
        Some("b"),
        "s2 still opens on its own tab"
    );

    let shown_now = new_tab(json!({ "space": "s2", "mod": "board" }), cx);
    let tab = shown_now["tab"].as_str().unwrap().to_owned();
    assert_eq!(shown(cx), ("s2".into(), tab));
}

#[gpui::test]
fn find_focus_survives_tab_and_space_switches(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    cx.update(gpui_base::init);
    let (view, cx) = open_window(
        cx,
        "unused",
        "",
        json!({
            "id": "main", "type": "block", "content": { "tab": "active" }
        }),
    );
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.model.add_space(
                "s1",
                "one",
                "",
                crate::model::Tab::new("a", "a", "pa", "t1"),
            );
            this.model
                .add_tab("s1", crate::model::Tab::new("b", "b", "pb", "t2"));
            this.model.add_space(
                "s2",
                "two",
                "",
                crate::model::Tab::new("c", "c", "pc", "t3"),
            );
            this.model.select_tab("a");
            this.sync_views(window, cx);
            this.dispatch("terminal.search", &json!({}), true, window, cx)
                .unwrap();
        })
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("n e e d l e");
    for (action, args) in [
        ("tab.select", json!({"id": "b"})),
        ("tab.select", json!({"id": "a"})),
        ("space.select", json!({"id": "s2"})),
        ("space.select", json!({"id": "s1"})),
    ] {
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.dispatch(action, &args, true, window, cx).unwrap();
            })
        });
        cx.run_until_parked();
        if args["id"] == "a" || args["id"] == "s1" {
            cx.update(|window, cx| {
                view.update(cx, |this, cx| {
                    let term = this.pane_term("pa").unwrap();
                    assert!(
                        !term.focus.is_focused(window),
                        "returning must not send a find query to the program"
                    );
                    assert!(this.pane_focus("pa", cx).unwrap().is_focused(window));
                    assert!(
                        this.focused_path(window, cx).contains("pa"),
                        "Find focus must keep the pane ring"
                    );
                })
            });
            cx.simulate_keystrokes("x");
        }
    }
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        view.update(cx, |this, _| {
            assert!(this.pane_term("pa").unwrap().focus.is_focused(window));
        })
    });
}
