use super::*;

#[test]
fn whistle_dispatch_keeps_overlay_focus_changes_in_command_order() {
    let (_, effects) = whistle_input(7, Value::Null, || {
        input_request(
            7,
            Request::Run {
                name: "pane.focus".into(),
                args: Value::Null,
            },
        );
        input_request(
            7,
            Request::OpenOverlay {
                id: "edit".into(),
                spec: json!({"mod": "nix-space-edit"}),
            },
        );
        input_request(7, Request::CloseOverlay { id: "edit".into() });
    });
    assert!(matches!(effects.as_slice(), [
        Request::Run { name, .. },
        Request::OpenOverlay { id, .. },
        Request::CloseOverlay { id: closed },
    ] if name == "pane.focus" && id == "edit" && closed == id));
    assert!(WHISTLE_INPUT.with_borrow(|input| input.is_none()));
}

#[test]
fn an_input_selection_uses_the_theme_selection_colour() {
    let mut tokens = gpui_base::SemanticThemeTokens::default();
    tokens.colors.accent = gpui::hsla(0.1, 0.5, 0.5, 1.0);
    tokens.colors.selection = gpui::hsla(0.6, 0.5, 0.5, 0.3);

    let style = gpui_base::input::InputEditorStyle::default().resolved(&tokens);

    assert_eq!(style.selection, tokens.colors.selection);
}

#[test]
fn picked_files_keep_the_pickers_order_and_cancel_is_null() {
    let picked = picked_files(Some(vec!["/b/2.txt".into(), "/a/1.txt".into()])).unwrap();
    assert_eq!(from_host(&picked), json!(["/b/2.txt", "/a/1.txt"]));
    assert_eq!(picked_files(None).unwrap(), HostValue::Null);
    assert_eq!(picked_files(Some(vec![])).unwrap(), HostValue::Null);
}

#[cfg(unix)]
#[test]
fn picked_files_rejects_a_path_that_would_name_a_different_file_after_conversion() {
    use std::os::unix::ffi::OsStringExt;

    let exact = "/a/bad-\u{fffd}.txt";
    let invalid = std::ffi::OsString::from_vec(b"/a/bad-\xff.txt".to_vec());
    let picked = picked_files(Some(vec![exact.into()])).unwrap();
    assert_eq!(from_host(&picked), json!([exact]));
    assert!(picked_files(Some(vec![exact.into(), invalid.into()])).is_err());
}

#[test]
fn exec_timeout_defaults_caps_and_rejects_invalid_values() {
    assert_eq!(exec_limit(None).unwrap(), EXEC_LIMIT);
    assert_eq!(
        exec_limit(Some(
            &HostObject::new().field("timeout", HostValue::Null).into()
        ))
        .unwrap(),
        EXEC_LIMIT
    );
    let options = |ms| HostObject::new().field("timeout", ms).into();
    assert_eq!(
        exec_limit(Some(&options(1250.0))).unwrap(),
        Duration::from_millis(1250)
    );
    assert_eq!(exec_limit(Some(&options(900_000.0))).unwrap(), EXEC_MAX);
    for ms in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(exec_limit(Some(&options(ms))).is_err());
    }
    assert!(exec_limit(Some(&HostObject::new().field("timeout", "30").into())).is_err());
}

#[cfg(unix)]
#[gpui::test]
async fn exec_returns_real_output_and_errors_under_the_test_scheduler(
    _cx: &mut gpui::TestAppContext,
) {
    let result = exec_future(
        "sh".into(),
        vec!["-c".into(), "printf out; printf err >&2; exit 7".into()],
        None,
        None,
        EXEC_LIMIT,
    )
    .await
    .unwrap();
    assert!(matches!(result.get("code"), Some(HostValue::Number(7.0))));
    assert!(matches!(result.get("stdout"), Some(HostValue::Str(s)) if s == "out"));
    assert!(matches!(result.get("stderr"), Some(HostValue::Str(s)) if s == "err"));
    assert!(
        exec_future(
            "herdr_test_missing_command_638".into(),
            vec![],
            None,
            None,
            EXEC_LIMIT
        )
        .await
        .is_err()
    );
    let error = exec_future(
        "sh".into(),
        vec!["-c".into(), "sleep 0.15; printf late".into()],
        None,
        None,
        Duration::from_millis(30),
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("0.03 s"), "{error}");
}

#[test]
fn loading_copies_reclaims_closed_command_channels_without_dispatch() {
    std::thread::spawn(|| {
        let inst = Instance {
            name: "test".into(),
            props: Value::Null,
        };
        let live = module(ModHost::Copy(inst.clone(), 1));
        for copy in 2..102 {
            drop(module(ModHost::Copy(inst.clone(), copy)));
            COMMANDS.with_borrow(|commands| assert!(commands.len() <= 2));
        }
        drop(live);
        let last = module(ModHost::Copy(inst, 102));
        COMMANDS.with_borrow(|commands| assert_eq!(commands.len(), 1));
        drop(last);
    })
    .join()
    .unwrap();
}

#[test]
fn keyboard_focus_is_opt_in_and_commands_only_reach_the_shown_copy() {
    for metadata in [json!({}), json!({"focusable": false})] {
        assert!(
            !serde_json::from_value::<discovery::Hint>(metadata)
                .unwrap()
                .focusable
        );
    }
    assert!(
        serde_json::from_value::<discovery::Hint>(json!({"focusable": true}))
            .unwrap()
            .focusable
    );

    let (first_tx, first) = async_channel::unbounded();
    let (second_tx, second) = async_channel::unbounded();
    let (hidden_tx, hidden) = async_channel::unbounded();
    COMMANDS.with_borrow_mut(|c| {
        *c = vec![
            (1, "same-mod".into(), first_tx),
            (2, "same-mod".into(), second_tx),
            (3, "same-mod".into(), hidden_tx),
        ]
    });
    set_shown_copies([1, 2].into());
    assert!(send_command_to(2, "focus"));
    assert_eq!(second.try_recv().unwrap(), "focus");
    assert!(first.is_empty());
    assert!(hidden.is_empty());
    assert!(!send_command_to(3, "focus"));
    assert!(!send_command_to(99, "focus"));
    // Existing mod key bindings still broadcast to every shown copy.
    assert!(send_command("same-mod", "existing-key"));
    assert_eq!(first.try_recv().unwrap(), "existing-key");
    assert_eq!(second.try_recv().unwrap(), "existing-key");
    assert!(hidden.is_empty());
    COMMANDS.with_borrow_mut(Vec::clear);
    set_shown_copies(Default::default());
}

#[cfg(unix)]
#[test]
fn known_agents_uses_snapshot_and_refreshes_changed_commands() {
    let snapshot = vec![json!({"key": "claude", "run": ["herdr_issue57_not_installed"]})];
    let first = std::thread::spawn(move || known_agents(None, snapshot))
        .join()
        .unwrap()
        .unwrap();
    assert_eq!(first[0]["run"], json!(["herdr_issue57_not_installed"]));
    assert_eq!(first[0]["installed"], false);
    let snapshot = vec![
        json!({"key": "claude", "run": ["printf"]}),
        json!({"key": "claude-alt", "run": ["printf"]}),
    ];
    let next = std::thread::spawn(move || known_agents(None, snapshot))
        .join()
        .unwrap()
        .unwrap();
    assert_eq!(next.as_array().unwrap().len(), 2);
    assert_eq!(next[0]["installed"], true);
    assert_eq!(next[1]["key"], "claude-alt");
    assert_eq!(next[1]["installed"], true);
}

#[test]
fn navigation_follows_mod_order() {
    let available = || vec!["t1".into(), "t2".into(), "t3".into()];
    AGENT_ORDER.with(|s| s.borrow_mut().clear());
    assert_eq!(agent_order(available()), available());
    AGENT_ORDER
        .with(|s| *s.borrow_mut() = vec!["t3".into(), "gone".into(), "t1".into(), "t3".into()]);
    assert_eq!(agent_order(available()), vec!["t3", "t1", "t2"]);
    assert!(agent_order(Vec::new()).is_empty());
    AGENT_ORDER.with(|s| *s.borrow_mut() = vec!["t2".into(), "t1".into(), "t3".into()]);
    assert_eq!(agent_order(available()), vec!["t2", "t1", "t3"]);
    AGENT_ORDER.with(|s| s.borrow_mut().clear());
}
