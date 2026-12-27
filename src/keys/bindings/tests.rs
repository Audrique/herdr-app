#[test]
fn keys_from_0_1_0_mean_the_same_now() {
    assert_eq!(super::saved_action("project.select:2"), "space.select:2");
    assert_eq!(super::saved_action("context.new"), "tab.new");
    assert_eq!(super::saved_action("mod.open:start"), "tab.new");
    assert_eq!(super::saved_action("pane.zoom"), "pane.zoom");
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn mac_shifted_punctuation_matches_existing_keys_files(cx: &mut gpui::TestAppContext) {
    use gpui::{KeybindingKeystroke, Keystroke, OperatingSystem};
    let bindings = cx
        .read(|cx| super::parse(include_str!("../shipped/desktop-keys.macos.json"), cx))
        .unwrap();
    for (base, shifted) in [("]", "}"), ("[", "{")] {
        let event = Keystroke {
            unshifted_key: Some(base.into()),
            ..Keystroke::parse_with_os(&format!("cmd-{shifted}"), OperatingSystem::Mac).unwrap()
        };
        assert!(bindings.iter().any(|binding| {
            binding.match_keystrokes(std::slice::from_ref(&event)) == Some(false)
        }));
    }
    // Layout-derived aliases, not a US punctuation lookup table.
    for (base, shifted) in [("=", "+"), ("-", "_"), ("ö", "Ö"), ("č", "Č"), ("7", "/")] {
        let event = Keystroke {
            unshifted_key: Some(base.into()),
            ..Keystroke::parse_with_os(&format!("cmd-{shifted}"), OperatingSystem::Mac).unwrap()
        };
        for keys in [format!("cmd-shift-{base}"), format!("cmd-{shifted}")] {
            let target = KeybindingKeystroke::from_keystroke(
                Keystroke::parse_with_os(&keys, OperatingSystem::Mac).unwrap(),
            );
            assert!(event.should_match(&target), "{keys}");
        }
    }
    assert!(
        Keystroke::parse("cmd-shift-]")
            .unwrap()
            .unshifted_key
            .is_none()
    );
    assert!(Keystroke::default().unshifted_key.is_none());
}

#[cfg(target_os = "linux")]
#[gpui::test]
fn linux_custom_help_binding_matches_shifted_slash(cx: &mut gpui::TestAppContext) {
    // Linux reports Ctrl+Shift+/ as Ctrl+? without the Shift modifier.
    let event = gpui::Keystroke::parse("ctrl-?").unwrap();
    let bindings = cx
        .read(|cx| super::parse(r#"{"global":{"ctrl-?":"app.help"}}"#, cx))
        .unwrap();
    assert!(
        bindings
            .iter()
            .any(|binding| binding.match_keystrokes(std::slice::from_ref(&event)) == Some(false))
    );
}

#[gpui::test]
fn object_bindings_pass_named_typed_arguments(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    for (name, args) in [
        ("layout.resize", json!({"id":"sidebar", "px":240})),
        (
            "tab.new",
            json!({"mod":"editor", "props":{"enabled":true, "items":[1,null,"a:b"]}}),
        ),
        ("app.help", json!({})),
    ] {
        let bindings = cx
            .read(|cx| {
                super::parse(
                    &json!({"global":{"f6":{"command":name,"args":args}}}).to_string(),
                    cx,
                )
            })
            .unwrap();
        assert_eq!(bindings.len(), 1);
        let action = bindings[0]
            .action()
            .as_any()
            .downcast_ref::<super::CommandBinding>()
            .unwrap();
        assert_eq!(action.command().unwrap(), (name.into(), args));
    }
    let bindings = cx
        .read(|cx| super::parse(r#"{"global":{"f6":{"command":"app.help"}}}"#, cx))
        .unwrap();
    let action = bindings[0]
        .action()
        .as_any()
        .downcast_ref::<super::CommandBinding>()
        .unwrap();
    assert_eq!(action.command().unwrap(), ("app.help".into(), json!({})));
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn object_bindings_resolve_native_app_actions_after_validation(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    for name in [
        "app.quit",
        "app.hide",
        "app.hide_others",
        "app.show_all",
        "app.settings",
    ] {
        let bindings = cx
            .read(|cx| super::parse(&json!({"global":{"f6":{"command":name}}}).to_string(), cx))
            .unwrap();
        let action = bindings[0]
            .action()
            .as_any()
            .downcast_ref::<super::CommandBinding>()
            .unwrap();
        let (command, args) = action.command().unwrap();
        assert_eq!(args, json!({}));
        let native = crate::platform::macos::action(&command).unwrap();
        let expected = crate::platform::macos::action(name).unwrap();
        assert!(native.partial_eq(expected.as_ref()));
        let bad = json!({"command":name,"args":{"typo":true}});
        assert!(super::CommandBinding::parse(bad.as_object().unwrap()).is_err());
    }
}

#[gpui::test]
fn bad_object_bindings_stay_bound_for_error_toasts(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    for value in [
        json!({}),
        json!({"command":3}),
        json!({"command":"unknown"}),
        json!({"command":"space.new:{work}"}),
        json!({"command":"app.help","extra":true}),
        json!({"command":"app.help","args":null}),
        json!({"command":"app.help","args":[]}),
        json!({"command":"app.help","args":"{}"}),
        json!({"command":"layout.resize","args":{"typo":240}}),
        json!({"command":"layout.resize","args":{"id":123,"px":240}}),
    ] {
        let bindings = cx
            .read(|cx| super::parse(&json!({"terminal":{"f6":value}}).to_string(), cx))
            .unwrap();
        assert_eq!(bindings.len(), 1, "{value}");
        assert_eq!(
            bindings[0].match_keystrokes(&[gpui::Keystroke::parse("f6").unwrap()]),
            Some(false)
        );
        let action = bindings[0]
            .action()
            .as_any()
            .downcast_ref::<super::CommandBinding>()
            .unwrap();
        assert!(action.command().is_err(), "{value}");
    }
}

#[gpui::test]
fn colon_payloads_stay_literal_including_valid_and_invalid_json(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    for value in [
        "{work}",
        "{}",
        "{",
        "  {bad}",
        r#"{"name":"work"}"#,
        r#"{"name":"work",}"#,
        r#"{"name":"work"} trailing"#,
        "hello:world",
        "",
        "3",
        "-1",
        "true",
        "null",
        "[]",
        "[broken",
        r#""name""#,
    ] {
        let action = format!("space.new:{value}");
        let bindings = cx
            .read(|cx| super::parse(&json!({"global":{"f6":action}}).to_string(), cx))
            .unwrap();
        let bound = bindings[0]
            .action()
            .as_any()
            .downcast_ref::<herdr_shell::action::ShellAction>()
            .unwrap();
        assert_eq!(bound.id(), action);
        let (name, payload) = bound.id().split_once(':').unwrap();
        assert_eq!(
            crate::commands::shorthand(crate::commands::find(name).unwrap(), payload),
            json!({"name":value})
        );
    }
    assert_eq!(
        crate::commands::shorthand(crate::commands::find("tab.select").unwrap(), "3"),
        json!({"index":3})
    );
}

#[gpui::test]
fn shipped_keys_load(cx: &mut gpui::TestAppContext) {
    for keys in [
        include_str!("../../../defaults/keys.json"),
        include_str!("../../../defaults/keys.macos.json"),
    ] {
        assert_eq!(cx.read(|cx| super::parse(keys, cx)).err(), None);
    }
}

#[gpui::test]
fn keys_parse_uses_dummy_mapper_even_when_platform_mapper_rewrites_shifted_keys(
    cx: &mut gpui::TestAppContext,
) {
    // Simulates WindowsKeyboardMapper rewriting `ctrl-shift-/` -> `ctrl-?`.
    let bindings = cx.update(|cx| {
        cx.set_key_equivalent_mapper(|mut keystroke, _use_key_equivalents| {
            if keystroke.modifiers.shift && keystroke.key == "/" {
                keystroke.modifiers.shift = false;
                keystroke.key = "?".into();
            }
            gpui::KeybindingKeystroke::from_keystroke(keystroke)
        });
        // Sanity check: KeyBinding::load WOULD rewrite ctrl-shift-/ under this mapper.
        let mapped = gpui::KeyBinding::load(
            "ctrl-shift-/",
            Box::new(gpui::NoAction),
            None,
            false,
            None,
            cx,
        )
        .unwrap();
        assert_eq!(mapped.keystrokes()[0].inner().key, "?");
        assert!(!mapped.keystrokes()[0].inner().modifiers.shift);

        // Real caller under test: keys::parse must bypass the rewriting mapper.
        super::parse(r#"{"global":{"ctrl-shift-/":"app.help"}}"#, cx).unwrap()
    });
    assert_eq!(bindings.len(), 1);
    let stroke = bindings[0].keystrokes()[0].inner();
    assert_eq!(stroke.key, "/");
    assert!(stroke.modifiers.control);
    assert!(stroke.modifiers.shift);
}
