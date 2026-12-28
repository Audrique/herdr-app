use super::*;

#[gpui::test]
fn shipped_initial_descriptions(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let start = Instant::now();
    let staged = Staged::new();
    let entries = staged.entries();
    for removed in [
        "mods/files",
        "mods/changes",
        "frame/palette",
        "frame/feedback",
        "frame/whatsnew",
        "mods/win98",
    ] {
        assert!(
            !entries.iter().any(|entry| entry == removed),
            "retired module {removed} is still shipped"
        );
    }
    let mut count = 0;
    for entry in &entries {
        for populated in [false, true] {
            let mut values = fixture(populated, props());
            if matches!(entry.as_str(), "mods/sheet-side" | "mods/sheet-tabs") {
                values.insert("checking".into(), json!(true));
            }
            describe_with_values(cx, &staged, entry, values, None).unwrap_or_else(|e| {
                panic!(
                    "{entry}/{}: {e:#}",
                    if populated { "populated" } else { "empty" }
                )
            });
            count += 1;
        }
    }
    eprintln!(
        "{count} initial-description cases ({} entries, each twice): {:?}",
        entries.len(),
        start.elapsed()
    );
}

#[gpui::test]
fn scheduled_tasks_and_automations_filter_the_same_rules(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let rule = |id, name, enabled, trigger| {
        json!({
            "id": id, "name": name, "enabled": enabled, "trigger": trigger,
            "revision": "r1", "since": 0, "history": [], "cwd": "/fixture/project",
            "agent": "codex", "prompt": "Review", "model": "", "effort": "", "command": "", "stop": ""
        })
    };
    let file = json!({"version": 1, "rules": [
        rule("clock", "Compare prices", false, json!({"kind":"days","every":2,"start":"2026-01-01","time":"09:00"})),
        rule("pr", "Review changes", true, json!({"kind":"pr","space":"s1","repo":"example/project","branch":"topic"}))
    ]});
    for (id, all) in [("tasks", false), ("automations", true)] {
        let mut values = fixture(true, json!({"bare":true,"selectionField":id}));
        values.insert(
            "layout".into(),
            json!({"id": id, "type": "block", "content": {"mod": id}}),
        );
        let (tree, _) = settled_description(
            cx,
            staged.path().join("mods").join(id),
            values,
            HostState {
                rules_file: Some(file.to_string()),
                ..HostState::default()
            },
        );
        for label in [
            "New scheduled task",
            "Compare prices",
            "Every 2 days at 09:00",
            "Paused",
        ] {
            assert!(tree.contains(label), "{id} missing {label}: {tree}");
        }
        for label in ["New PR automation", "Review changes", "Watching"] {
            assert_eq!(tree.contains(label), all, "{id} / {label}: {tree}");
        }
    }
}

#[gpui::test]
fn a_described_mod_leaves_no_folder_behind(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let path = staged.path().to_owned();
    describe(
        cx,
        &staged,
        "mods/sheet-side",
        true,
        json!({"part":"agents"}),
        None,
    )
    .unwrap();
    drop(staged);
    cx.run_until_parked();
    assert!(
        !path.exists(),
        "left behind: {:?}",
        std::fs::read_dir(&path).map(|d| d.flatten().map(|e| e.file_name()).collect::<Vec<_>>())
    );
}

#[gpui::test]
fn check_materializes_retained_elements_in_a_rendered_view(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for body in [
        "v_flex().h(400).child(v_virtual_list('rows', 0, 28, (i) => 'a', () => { throw new Error('deferred rows ran'); }))",
        "v_flex().h(400).child(v_virtual_list('rows', 1, 28, (i) => 'a', () => { throw new Error('deferred rows ran'); }))",
        "div().w(100).h(50).left(10).transition('left', 200)",
        "div().w(100).h(50).transition('width', 200)",
        "div().w(100).h(50).left(10).spring('left')",
        "div().opacity(0.5).transition('opacity', 200)",
    ] {
        std::fs::write(staged.path().join("main.js"), format!(
            "import {{ View, div }} from 'gpui-kit'; import {{ v_flex, v_virtual_list }} from 'gpui-base'; export default class Demo extends View {{ render() {{ return {body}; }} }}"
        )).unwrap();
        let runtime = ShellRuntime::new().unwrap();
        let window = cx.add_window(|_, _| Empty);
        let description = window
            .update(cx, |_, window, cx| {
                runtime.check(
                    herdr_shell::ApplicationSource::open(staged.path()).unwrap(),
                    Policy::new(),
                    window,
                    cx,
                )
            })
            .unwrap()
            .unwrap();
        assert!(!description.is_empty(), "{body}");
        gpui::AnyWindowHandle::from(window)
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
    }
}

#[gpui::test]
fn local_state_and_overlay_initial_descriptions(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let start = Instant::now();
    let staged = Staged::new();
    for page in 1..=4 {
        let tree = describe(
            cx,
            &staged,
            "frame/welcome",
            true,
            props(),
            Some(&format!("this.page = {page};")),
        )
        .unwrap();
        let expected = [
            "Herdr runs your terminals in the background",
            "Add your other machines",
            "Utilities",
            "Whistle",
        ][page - 1];
        assert!(tree.contains(expected), "welcome page {page}: {tree}");
    }
    // Reviewed overlay contract table, not extracted from arbitrary JS call sites.
    let scenarios = [
        (
            "mods/menu",
            json!({"tab":"pane","target":{"pane":"p1","terminal":"t1"}}),
        ),
        (
            "mods/menu",
            json!({"tab":"tab","target":{"id":"tab1","space":"s1"}}),
        ),
        ("mods/sheet-side", json!({"menu":"space","space":"s1"})),
        ("mods/prompt", json!({"machines":true})),
        (
            "mods/confirm",
            json!({"title":"Close space?","command":{"name":"space.close","args":{"id":"s1"}}}),
        ),
        (
            "mods/toast",
            json!({"title":"Done","body":"Build complete","level":"success","action":{"name":"app.help"}}),
        ),
        ("mods/peek", json!({"terminal":"t1"})),
        ("mods/peek", json!({"terminal":"missing"})),
        (
            "mods/nix-space-create",
            json!({"action":"New session","target":"@standalone"}),
        ),
        ("mods/worktree", json!({"space":"s1","action":"new"})),
        ("mods/worktree", json!({"space":"s1","action":"remove"})),
    ];
    let entries = staged.entries();
    for (entry, patch) in scenarios {
        assert!(
            entries.iter().any(|e| e == entry),
            "orphan scenario: {entry}"
        );
        let mut p = props();
        p.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        let tree = describe(cx, &staged, entry, true, p, None).unwrap();
        if patch["tab"] == "pane" {
            let at = |label: &str| {
                tree.find(label)
                    .unwrap_or_else(|| panic!("{label} missing: {tree}"))
            };
            assert!(
                at("Rename") < at("Split right"),
                "Rename leads the pane menu: {tree}"
            );
        }
    }
    eprintln!(
        "18 local-state/overlay cases, each twice: {:?}",
        start.elapsed()
    );
}

#[gpui::test]
fn duplicate_element_negative_control(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let dir = staged.path().join("negative");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("main.js"), "import { View, div } from 'gpui-kit'; export default class Bad extends View { render() { const child = div().child('reused'); return div().child(div().child(child)).child(div().child(child)); } }").unwrap();
    let error = describe(cx, &staged, "negative", false, props(), None).unwrap_err();
    assert!(
        format!("{error:#}").contains("already added to a parent"),
        "{error:#}"
    );
}

#[gpui::test]
fn shipped_layouts_and_keys(cx: &mut gpui::TestAppContext) {
    let staged = Staged::new();
    let mods: BTreeSet<_> = staged
        .entries()
        .into_iter()
        .filter_map(|p| p.strip_prefix("mods/").map(str::to_owned))
        .collect();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("defaults/layouts");
    let mut layouts = BTreeSet::new();
    fn references(v: &Value, mods: &BTreeSet<String>) {
        match v {
            Value::Object(o) => {
                if let Some(Value::String(name)) = o.get("mod") {
                    assert!(mods.contains(name), "unknown layout mod {name}");
                }
                for v in o.values() {
                    references(v, mods);
                }
            }
            Value::Array(a) => {
                for v in a {
                    references(v, mods);
                }
            }
            _ => {}
        }
    }
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        serde_json::from_str::<Node>(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        references(&serde_json::from_str::<Value>(&text).unwrap(), &mods);
        layouts.insert(path.file_stem().unwrap().to_str().unwrap().to_owned());
    }
    assert_eq!(
        layouts,
        crate::workspace::SHIPPED
            .into_iter()
            .map(str::to_owned)
            .collect()
    );
    for text in [
        DESKTOP_KEYS,
        include_str!("../../../../defaults/keys.macos.json"),
    ] {
        cx.read(|cx| crate::keys::parse(text, cx)).unwrap();
        let sections: BTreeMap<String, BTreeMap<String, String>> =
            serde_json::from_str(text).unwrap();
        for bindings in sections.values() {
            for action in bindings.values() {
                let name = action.split(':').next().unwrap();
                if let Some(command) = crate::commands::find(name) {
                    let args = match action.split_once(':') {
                        Some((_, value)) => {
                            assert!(
                                !command.args.is_empty(),
                                "unexpected shipped key argument {action}"
                            );
                            crate::commands::shorthand(command, value)
                        }
                        None => Value::Null,
                    };
                    crate::commands::validate_args(command, &args).unwrap();
                    assert!(
                        crate::commands::missing(command, &args).is_none(),
                        "missing shipped key argument {action}"
                    );
                }
                assert!(
                    action == "terminal"
                        || action.starts_with("send:")
                        || crate::commands::COMMANDS.iter().any(|c| c.name == name),
                    "unknown shipped key action {action}"
                );
            }
        }
    }
}

#[gpui::test]
fn browser_starts_with_an_address_and_collapsed_settings(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let mut values = fixture(true, json!({"selectionField":"browser"}));
    values.insert(
        "layout".into(),
        json!({"type":"block","id":"browser","content":{"mod":"nix-browser"}}),
    );
    values.insert("spaces".into(), json!([{"id":"s","active":true}]));
    let tree = describe_with_values(cx, &staged, "mods/nix-browser", values, None).unwrap();
    for id in ["browser-address", "browser-settings"] {
        assert!(tree.contains(id), "{tree}");
    }
    for label in [
        "Current profile",
        "Open links in Herdr",
        "Preview",
        "Open persistent browser",
    ] {
        assert!(!tree.contains(label), "{tree}");
    }
}
