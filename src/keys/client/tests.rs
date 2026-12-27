use super::*;
const LINUX: OperatingSystem = OperatingSystem::Linux;

fn with_whistle_defaults(sections: Sections) -> Sections {
    Client::default().apply(sections, true, LINUX)
}

#[test]
fn shipped_shortcuts_stay_terminal_only_and_history_is_scoped_to_whistle() {
    for text in [
        include_str!("../../../defaults/keys.json"),
        include_str!("../../../defaults/keys.macos.json"),
    ] {
        let keys: Sections = serde_json::from_str(text).unwrap();
        assert!(keys["global"].is_empty());
        assert_eq!(keys.len(), 2);
        for (key, action) in &keys["terminal"] {
            assert!(
                matches!(action, Binding::String(action) if action.starts_with("send:") ||
                    matches!(action.as_str(), "terminal.copy" | "terminal.paste" | "terminal.paste_image" | "terminal.search" | "terminal.select_all")),
                "{key}"
            );
        }
        let keys = with_whistle_defaults(keys);
        assert_eq!(keys.len(), 4);
        assert_eq!(keys["mod:nix-whistle"].len(), 2);
        for (key, expected) in [("ctrl-z", "app.undo"), ("ctrl-shift-z", "app.history")] {
            assert!(
                matches!(&keys["mod:nix-whistle"][key], Binding::String(action) if action == expected)
            );
        }
        assert_eq!(keys["layout:main"].len(), 1);
        assert!(
            matches!(&keys["layout:main"]["ctrl-space"], Binding::String(action) if action == "nix-whistle.mode:whistle")
        );
        assert!(
            !keys
                .values()
                .any(|bindings| bindings.contains_key("ctrl-shift-t"))
        );
    }
}

#[test]
fn whistle_history_defaults_yield_independently_to_bindings_and_chords() {
    let custom = |text| with_whistle_defaults(serde_json::from_str(text).unwrap());
    let keys = custom(r#"{"global":{"ctrl-shift-z":"app.undo"}}"#);
    assert!(!keys["mod:nix-whistle"].contains_key("ctrl-shift-z"));
    assert!(keys["mod:nix-whistle"].contains_key("ctrl-z"));

    let keys = custom(r#"{"terminal":{"secondary-z x":"terminal"}}"#);
    assert!(!keys["mod:nix-whistle"].contains_key("ctrl-z"));
    assert!(keys["mod:nix-whistle"].contains_key("ctrl-shift-z"));

    let keys = custom(
        r#"{"layout:main":{"ctrl-Z":"app.help"},"mod:nix-whistle":{"ctrl-z":"app.history"}}"#,
    );
    assert_eq!(keys["mod:nix-whistle"].len(), 1);
    assert!(
        matches!(&keys["mod:nix-whistle"]["ctrl-z"], Binding::String(action) if action == "app.history")
    );
}

#[test]
fn mode_switch_respects_user_chords_and_bindings() {
    let custom = |text| with_whistle_defaults(serde_json::from_str(text).unwrap());
    let keys = custom(r#"{"global":{"ctrl-space x":"app.help"}}"#);
    assert!(keys["layout:main"].contains_key("ctrl-shift-space"));
    let keys = custom(r#"{"terminal":{"ctrl-space":"terminal","ctrl-shift-space":"terminal"}}"#);
    assert!(!keys.contains_key("layout:main"));
}

#[test]
fn native_overrides_replace_instead_of_extending_implicit_defaults() {
    let client = Client::parse(
        Some(
            r#"{
            "desktop":{"whistle":["ctrl-g","f6"],"undo":[],"history":["ctrl-shift-y"]},
            "terminal":{"search":["f4"],"paste-image":[]},
            "review":{"previous-file":[","]}
        }"#,
        ),
        LINUX,
    )
    .unwrap();
    let keys = client.apply(defaults(), true, LINUX);
    let main = &keys["layout:main"];
    assert_eq!(main.len(), 2);
    for key in ["ctrl-g", "f6"] {
        assert!(matches!(&main[key], Binding::String(a) if a == "nix-whistle.mode:whistle"));
    }
    let whistle = &keys["mod:nix-whistle"];
    assert_eq!(whistle.len(), 1);
    assert!(matches!(&whistle["ctrl-shift-y"], Binding::String(a) if a == "app.history"));
    assert!(matches!(&keys["terminal"]["f4"], Binding::String(a) if a == "terminal.search"));
    assert!(
        !keys["terminal"]
            .values()
            .any(|b| matches!(b, Binding::String(a) if a == "terminal.paste_image"))
    );
    assert!(
        !client
            .apply(defaults(), false, LINUX)
            .contains_key("layout:main")
    );
}

#[cfg(target_os = "linux")]
#[test]
fn typing_conflicts_follow_actual_native_shortcuts_and_personal_chord_prefixes() {
    let conflict = |client: &str, section: &str, key: &str, action: &str| {
        Client::parse(Some(client), LINUX)
            .unwrap()
            .typing_conflict(&[(section.into(), key.into(), action.into())])
    };
    for (section, key, action, owner) in [
        (
            "layout:main",
            "ctrl-g",
            "nix-whistle.mode:whistle",
            "desktop.whistle",
        ),
        ("mod:nix-whistle", "ctrl-g", "app.undo", "desktop.undo"),
        ("terminal", "ctrl-g", "terminal.search", "terminal.search"),
        ("global", "ctrl-g y", "send:private", "keys.json"),
    ] {
        let error = conflict(
            r#"{"movement":{"type":["secondary-g","w"]}}"#,
            section,
            key,
            action,
        )
        .unwrap();
        assert!(error.contains(owner) && error.contains("movement.type"));
        assert!(!error.contains("private"));
    }
    assert!(conflict("{}", "mod:nix-whistle", "i", "app.history").is_some());
    assert!(conflict("{}", "terminal", "i", "terminal").is_none());
    assert!(conflict("{}", "layout:other", "i", "app.undo").is_none());
    assert!(conflict("{}", "global", "ctrl-g i", "app.help").is_none());
    assert!(conflict(r#"{"movement":{"type":["w"]}}"#, "global", "i", "app.help").is_none());
}

#[cfg(not(target_os = "macos"))]
#[test]
fn swaps_are_order_independent_and_personal_keys_and_chords_win() {
    let client = Client::parse(
        Some(
            r#"{
            "desktop":{"whistle":["ctrl-g","ctrl-b"]},
            "terminal":{"copy":["ctrl-shift-v"],"paste":["ctrl-shift-c"],"search":["f4","f6"]}
        }"#,
        ),
        LINUX,
    )
    .unwrap();
    let mut keys = defaults();
    keys.get_mut("global")
        .unwrap()
        .insert("secondary-g z".into(), Binding::String("app.help".into()));
    let terminal = keys.get_mut("terminal").unwrap();
    terminal.insert("ctrl-insert".into(), Binding::String("app.help".into()));
    terminal.insert("f4".into(), Binding::String("terminal".into()));
    let keys = client.apply(keys, true, LINUX);
    assert!(!keys["layout:main"].contains_key("ctrl-g"));
    assert!(keys["layout:main"].contains_key("ctrl-b"));
    let keys = &keys["terminal"];
    assert!(!keys.contains_key("shift-insert"));
    assert!(!keys.contains_key("ctrl-shift-f"));
    for (key, action) in [
        ("ctrl-shift-c", "terminal.paste"),
        ("ctrl-shift-v", "terminal.copy"),
        ("ctrl-insert", "app.help"),
        ("f4", "terminal"),
        ("f6", "terminal.search"),
    ] {
        assert!(matches!(&keys[key], Binding::String(a) if a == action));
    }
}

#[cfg(not(target_os = "macos"))]
#[test]
fn full_reference_does_not_restore_deliberately_unbound_terminal_actions() {
    let client = Client::parse(
        Some(r#"{"terminal":{"copy":["ctrl-insert","ctrl-shift-c"]}}"#),
        LINUX,
    )
    .unwrap();
    let keys = client.apply(
        serde_json::from_str(r#"{"terminal":{}}"#).unwrap(),
        false,
        LINUX,
    );
    assert!(keys["terminal"].is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn published_desktop_terminal_and_dialog_aliases_match_shipped_keys() {
    let client =
        Client::parse(Some(include_str!("../../../docs/keybindings.json")), LINUX).unwrap();
    assert_eq!(client.desktop.len(), DESKTOP.len());
    for &(name, _, _, key) in DESKTOP {
        assert_eq!(client.desktop[name], [key]);
    }
    let stock = defaults();
    assert_eq!(client.terminal.len(), TERMINAL.len());
    for &(name, action) in TERMINAL {
        let mut keys = client.terminal[name].clone();
        keys.sort();
        assert_eq!(keys, shipped_terminal(&stock, action));
    }
    assert_eq!(
        client.dialog,
        serde_json::from_str::<Aliases>(include_str!("../dialog.json")).unwrap()
    );
}

#[test]
fn fallback_does_not_take_an_explicit_alias() {
    let client = Client::parse(
        Some(r#"{"desktop":{"history":["ctrl-shift-space"]}}"#),
        LINUX,
    )
    .unwrap();
    let keys = client.apply(
        serde_json::from_str(r#"{"global":{"ctrl-space":"app.help"}}"#).unwrap(),
        true,
        LINUX,
    );
    assert!(keys["mod:nix-whistle"].contains_key("ctrl-shift-space"));
    assert!(!keys.contains_key("layout:main"));
}

#[test]
fn reject_unknown_keys_bad_shapes_and_conflicts_with_unmodified_actions() {
    for text in [
        "[]",
        "{",
        r#"{"desktop":{"unknown":[]}}"#,
        r#"{"terminal":{"copy":"f1"}}"#,
        r#"{"desktop":{"undo":[""]}}"#,
        r#"{"desktop":{"undo":["ctrl-g g"]}}"#,
        r#"{"desktop":{"undo":["ctrl-whatever"]}}"#,
        r#"{"desktop":{"undo":["ctrl-"]}}"#,
        r#"{"desktop":{"undo":["ctrl-shift-z"]}}"#,
        r#"{"desktop":{"undo":["ctrl-G"]},"terminal":{"copy":["secondary-shift-g"]}}"#,
    ] {
        assert!(Client::parse(Some(text), LINUX).is_err(), "{text}");
    }
}
