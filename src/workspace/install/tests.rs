use super::*;
use crate::layout_sync::State;
use serde_json::json;

#[test]
fn upgrades_and_retirement_leave_editor_files_in_place() {
    let scratch = crate::test_home();
    let home = scratch.path();
    let mods = home.join("mods");
    let record = home.join("installed.json");
    let sync = |files: &[(&str, &[u8])]| {
        assert!(
            Bundle::Default
                .sync(&mods, &record, files)
                .unwrap()
                .is_empty()
        );
    };
    sync(&[("a/main.js", b"v1"), ("a/lib/old.js", b"old")]);
    let dir = mods.join("a");
    std::fs::create_dir(dir.join(".vscode")).unwrap();
    let settings = dir.join(".vscode/settings.json");
    let config = dir.join("jsconfig.json");
    std::fs::write(&settings, r#"{"editor.tabSize": 7}"#).unwrap();
    std::fs::write(&config, r#"{"exclude": ["mine"]}"#).unwrap();
    let check_editor = || {
        assert_eq!(
            std::fs::read_to_string(&settings).unwrap(),
            r#"{"editor.tabSize": 7}"#
        );
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            r#"{"exclude": ["mine"]}"#
        );
    };
    sync(&[("a/main.js", b"v2")]);
    assert_eq!(std::fs::read_to_string(dir.join("main.js")).unwrap(), "v2");
    assert!(!dir.join("lib").exists());
    check_editor();
    sync(&[]);
    assert!(!dir.join("main.js").exists());
    check_editor();
}

#[test]
fn opening_a_bundled_view_does_not_block_its_next_upgrade() {
    let scratch = crate::test_home();
    let home = scratch.path();
    let mods = home.join("mods");
    let record = home.join("installed-addons.json");
    let dir = mods.join("nix-browser");
    let sync = |files: &[(&str, &[u8])]| {
        assert!(
            Bundle::Addon
                .sync(&mods, &record, files)
                .unwrap()
                .is_empty()
        );
    };
    sync(&[
        ("nix-browser/main.js", b"preview"),
        ("nix-browser/shared/input/keys.js", br#"import "gpui-kit";"#),
    ]);
    herdr_shell::write_type_declarations(&dir, &herdr_shell::Policy::new()).unwrap();
    let nested = dir.join("shared/input/gpui-kit.d.ts");
    let types = std::fs::read(&nested).unwrap();
    sync(&[
        ("nix-browser/main.js", b"launcher"),
        ("nix-browser/launcher.js", b"open"),
    ]);
    assert_eq!(std::fs::read(dir.join("main.js")).unwrap(), b"launcher");
    assert_eq!(std::fs::read(dir.join("launcher.js")).unwrap(), b"open");
    assert!(!dir.join("shared/input/keys.js").exists());
    assert_eq!(std::fs::read(&nested).unwrap(), types);

    // The old folder now only holds the editor declaration.
    sync(&[("nix-browser/main.js", b"updated")]);
    assert_eq!(std::fs::read(dir.join("main.js")).unwrap(), b"updated");
    let personal = dir.join("shared/input/jsconfig.json");
    std::fs::write(&personal, b"personal").unwrap();
    sync(&[("nix-browser/main.js", b"another")]);
    assert_eq!(std::fs::read(dir.join("main.js")).unwrap(), b"updated");
    assert_eq!(std::fs::read(personal).unwrap(), b"personal");
}

#[test]
fn upgrading_preserves_personal_dotfiles_in_stock_mods() {
    let scratch = crate::test_home();
    let home = scratch.path();
    let mods = home.join("mods");
    let record = home.join("installed.json");
    Bundle::Default
        .sync(&mods, &record, &[("a/main.js", b"v1")])
        .unwrap();
    std::fs::write(mods.join("a/.preferences"), "personal").unwrap();

    let recovered = Bundle::Default
        .sync(&mods, &record, &[("a/main.js", b"v2")])
        .unwrap();
    assert_eq!(recovered, ["a-edited"]);
    assert_eq!(
        std::fs::read_to_string(mods.join("a/main.js")).unwrap(),
        "v2"
    );
    assert_eq!(
        std::fs::read_to_string(mods.join("a-edited/.preferences")).unwrap(),
        "personal"
    );
}

#[cfg(unix)]
#[test]
fn upgrading_preserves_a_linked_mod_even_if_its_contents_match() {
    use std::os::unix::fs::symlink;
    let scratch = crate::test_home();
    let home = scratch.path();
    let mods = home.join("mods");
    let record = home.join("installed.json");
    Bundle::Default
        .sync(&mods, &record, &[("a/main.js", b"v1")])
        .unwrap();
    std::fs::rename(mods.join("a"), home.join("personal")).unwrap();
    symlink("../personal", mods.join("a")).unwrap();

    let recovered = Bundle::Default
        .sync(&mods, &record, &[("a/main.js", b"v2")])
        .unwrap();
    assert_eq!(recovered, ["a-edited"]);
    assert_eq!(
        std::fs::read_to_string(mods.join("a/main.js")).unwrap(),
        "v2"
    );
    assert_eq!(
        std::fs::read_link(mods.join("a-edited")).unwrap(),
        Path::new("../personal")
    );
    assert_eq!(
        std::fs::read_to_string(home.join("personal/main.js")).unwrap(),
        "v1"
    );
}

#[test]
fn upgrading_preserves_prior_layout_backups_and_detached_state() {
    let scratch = crate::test_home();
    let home = scratch.path();
    let dir = home.join("layouts");
    std::fs::create_dir_all(dir.join(".state")).unwrap();
    let prior = dir.join(format!("main.json.before-{}", env!("CARGO_PKG_VERSION")));
    std::fs::write(&prior, "previous upgrade").unwrap();
    std::fs::write(dir.join("main.json"), "unknown layout").unwrap();
    let stock = [("main", r#"{"type":"block","id":"root"}"#)];
    sync_layouts(home, &stock).unwrap();
    assert_eq!(std::fs::read_to_string(&prior).unwrap(), "previous upgrade");
    assert!(std::fs::read_dir(&dir).unwrap().flatten().any(|entry| {
        std::fs::read_to_string(entry.path()).is_ok_and(|s| s == "unknown layout")
    }));

    let state = dir.join(".state/main-edited.json");
    std::fs::write(&state, "previous clicks").unwrap();
    std::fs::write(dir.join("main.json"), "my changes").unwrap();
    sync_layouts(home, &stock).unwrap();
    assert_eq!(std::fs::read_to_string(state).unwrap(), "previous clicks");
    assert_eq!(
        std::fs::read_to_string(dir.join("main-edited-2.json")).unwrap(),
        "my changes"
    );
}

#[test]
fn an_added_file_makes_a_shipped_mod_edited() {
    let scratch = crate::test_home();
    let dir = scratch.path();
    std::fs::create_dir_all(dir.join("icons")).unwrap();
    std::fs::write(dir.join("main.js"), "a").unwrap();
    std::fs::write(dir.join("icons/x.svg"), "b").unwrap();
    let files: Files = [
        ("main.js".to_owned(), fingerprint(b"a")),
        ("icons/x.svg".to_owned(), fingerprint(b"b")),
    ]
    .into();
    assert!(Bundle::Default.verified_copy(dir, &files).is_some());
    std::fs::write(dir.join("gpui-kit.d.ts"), "generated").unwrap();
    std::fs::write(dir.join("jsconfig.json"), "generated").unwrap();
    assert!(Bundle::Default.verified_copy(dir, &files).is_some());
    std::fs::write(dir.join(".DS_Store"), "finder").unwrap();
    std::fs::create_dir(dir.join(".vscode")).unwrap();
    std::fs::write(dir.join(".vscode/settings.json"), "{}").unwrap();
    let copy = Bundle::Default.verified_copy(dir, &files).unwrap();
    std::fs::write(dir.join("mine.js"), "c").unwrap();
    assert!(Bundle::Default.verified_copy(dir, &files).is_none());
    copy.remove().unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("mine.js")).unwrap(), "c");
}

#[test]
fn cloned_mods_rewrite_assets_and_self_overlays_and_reject_nonobject_metadata() {
    let scratch = crate::test_home();
    let root = scratch.path();
    std::fs::create_dir_all(root.join("original")).unwrap();
    std::fs::write(root.join("original/mod.json"), "{}").unwrap();
    std::fs::write(root.join("original/main.js"), r#"const ASSETS = "mods/original"; const icon = 'mods/original/icon.svg'; openOverlay({ mod: "original" });"#).unwrap();
    std::fs::write(root.join("original/icon.svg"), "<svg/>").unwrap();
    clone_mod_at(root, "original", "copy").unwrap();
    let text = std::fs::read_to_string(root.join("copy/main.js")).unwrap();
    assert!(
        text.contains("\"mods/copy\"")
            && text.contains("'mods/copy/icon.svg'")
            && text.contains("mod: \"copy\"")
    );
    assert_eq!(
        std::fs::read_to_string(root.join("copy/icon.svg")).unwrap(),
        "<svg/>"
    );
    assert!(clone_mod_at(root, "original", "copy").is_err());
    for invalid in ["[]", "42", "true", "null", "\"text\""] {
        std::fs::write(root.join("original/mod.json"), invalid).unwrap();
        assert!(clone_mod_at(root, "original", "bad").is_err());
        assert!(!root.join("bad").exists());
    }
}

#[test]
fn layout_formatting_is_not_an_edit_and_rescued_clicks_still_apply() {
    use crate::layout::{Node, Size};
    let scratch = crate::test_home();
    let root = scratch.path();
    let dir = root.join("layouts");
    std::fs::create_dir_all(dir.join(".state")).unwrap();
    std::fs::create_dir_all(dir.join(".base")).unwrap();
    let shipped = r#"{"id":"root","type":"block","content":{"mod":"files"},"size":{"px":360}}"#;
    // No record: formatting, BOM and whole-number floats are not edits.
    std::fs::write(dir.join("main.json"), "\u{feff}{\r\n \"type\":\"block\", \"id\":\"root\", \"size\":{\"px\":360.0}, \"content\":{\"mod\":\"files\"}}").unwrap();
    sync_layouts(root, &[("main", shipped)]).unwrap();
    assert!(!dir.join("main-edited.json").exists());
    assert!(!dir.join(".base").exists());
    let mut file: Node = serde_json::from_str(shipped).unwrap();
    file.size = Some(Size::Px { px: 400.0 });
    std::fs::write(dir.join("main.json"), crate::layout_sync::text_of(&file)).unwrap();
    let path = root.join("settings.json");
    std::fs::write(
        &path,
        r#"{"layouts":{"main":{"compact":true},"main-edited":{"keep":false}},"extra":17}"#,
    )
    .unwrap();
    let mut shown = file.clone();
    shown.size = Some(Size::Px { px: 500.0 });
    let mut state = State::between(&file, &shown);
    state.file = serde_json::to_value(&file).ok();
    std::fs::write(
        dir.join(".state/main.json"),
        serde_json::to_string(&state).unwrap(),
    )
    .unwrap();
    sync_layouts(root, &[("main", shipped)]).unwrap();
    let mut rescued: Node =
        serde_json::from_str(&std::fs::read_to_string(dir.join("main-edited-2.json")).unwrap())
            .unwrap();
    let mut clicks: State = serde_json::from_str(
        &std::fs::read_to_string(dir.join(".state/main-edited-2.json")).unwrap(),
    )
    .unwrap();
    clicks.forget_since_saved(&rescued);
    clicks.apply(&mut rescued);
    assert_eq!(rescued.size, Some(Size::Px { px: 500.0 }));
    let settings: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        settings,
        json!({"layouts":{"main":{"compact":true},"main-edited":{"keep":false},"main-edited-2":{"compact":true}},"extra":17})
    );

    std::fs::write(dir.join("main.json"), crate::layout_sync::text_of(&file)).unwrap();
    let oversized_copy =
        json!({"layouts":{"main":{"keep":"x".repeat(crate::workspace::text::LIMIT as usize * 3 / 4)}}})
            .to_string();
    std::fs::write(&path, &oversized_copy).unwrap();
    sync_layouts(root, &[("main", shipped)]).unwrap();
    assert!(dir.join("main-edited.json").exists());
    assert_eq!(
        std::fs::read_to_string(dir.join("main.json")).unwrap(),
        shipped
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), oversized_copy);
}

#[test]
fn imported_state_goes_to_the_stores_the_main_layout_actually_reads() {
    let scratch = crate::test_home();
    let home = scratch.path();
    let main: Node =
        serde_json::from_str(include_str!("../../../defaults/layouts/main.json")).unwrap();
    let cases = [
        ("agents", "pins", "agents.pendingPins", r#"["cloud/t1"]"#),
        (
            "agents",
            "changed",
            "agents.changed",
            r#"{"t1":{"s":"working","at":1}}"#,
        ),
        (
            "spaces",
            "machines.folded",
            "machines.folded",
            r#"[null,"cloud"]"#,
        ),
        (
            "spaces",
            "machines.reconnecting",
            "machines.reconnecting",
            r#"{"cloud":{"removed":true}}"#,
        ),
        ("tabs", "panels", "panels", r#"{"s1":"tasks"}"#),
    ];
    for id in ["agents", "spaces", "tabs"] {
        let path = home.join("data").join(id).join("store.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut store = json!({"ignore": "unrelated"});
        for (block, from, _, text) in cases {
            if block == id {
                store[from] = json!(text);
            }
        }
        std::fs::write(path, store.to_string()).unwrap();
    }
    import_shipped_stores(home);
    for (id, _, to, text) in cases {
        let Some(crate::layout::Content::Mod { name, props }) =
            main.find(id).and_then(Node::content)
        else {
            panic!("missing layout mod {id}");
        };
        let path = mod_store_path(home, name, props);
        let bytes = std::fs::read(&path)
            .unwrap_or_else(|e| panic!("missing {id} state at {}: {e}", path.display()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "imported data is a private mod store");
        }
        let mut store: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(store[to], text);
        assert!(store.get("ignore").is_none());
        store[to] = json!("edited");
        std::fs::write(&path, store.to_string()).unwrap();
        import_shipped_stores(home);
        assert_eq!(std::fs::read_to_string(path).unwrap(), store.to_string());
    }
}

#[test]
fn oversized_legacy_stores_do_not_create_a_replacement() {
    let scratch = crate::test_home();
    let root = scratch.path();
    std::fs::create_dir_all(root.join("data/tabs")).unwrap();
    let source = root.join("data/tabs/store.json");
    let path = mod_store_path(root, "sheet-tabs", &Value::Null);
    let seed = || import_shipped_store(root, "tabs", &path, &[("panels", "panels")]);

    for data in [
        json!({"panels": "{}", "ignored": "x".repeat(8 * 1024 * 1024)}),
        json!({"panels": "\"".repeat(512 * 1024)}),
    ] {
        std::fs::write(&source, data.to_string()).unwrap();
        assert!(seed().is_err());
        assert!(!path.exists());
    }

    let at_limit = json!({"panels": "x".repeat(1024 * 1024 - 2)});
    std::fs::write(source, at_limit.to_string()).unwrap();
    seed().unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap(),
        at_limit
    );
}

#[test]
fn an_untouched_preview_layout_is_upgraded_without_a_rescue_copy() {
    let scratch = crate::test_home();
    let root = scratch.path();
    let dir = root.join("layouts");
    std::fs::create_dir_all(&dir).unwrap();
    let preview = r#"{"id":"root","type":"block","options":{"z":{"kind":"switch","label":"Z","default":false},"a":{"kind":"switch","label":"A","default":false}}}"#;
    let shipped = r#"{"id":"root","type":"block","padding":8}"#;
    let hash = layout_fingerprint(preview);
    assert_ne!(hash.sorted, hash.ordered);
    std::fs::write(dir.join("main.json"), preview).unwrap();
    std::fs::write(
        root.join("installed.json"),
        json!({"layout:main": {"json": hash.ordered}}).to_string(),
    )
    .unwrap();
    sync_layouts(root, &[("main", shipped)]).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("main.json")).unwrap(),
        shipped
    );
    assert!(!dir.join("main-edited.json").exists());
}

#[test]
fn a_0_1_x_layout_is_kept_aside_quietly_not_rescued() {
    let scratch = crate::test_home();
    let root = scratch.path();
    let dir = root.join("layouts");
    std::fs::create_dir_all(&dir).unwrap();
    // 0.1.x wrote no record of what it installed.
    std::fs::write(
        dir.join("main.json"),
        r#"{"id":"root","type":"block","content":{"mod":"old"}}"#,
    )
    .unwrap();
    let recovered = sync_layouts(
        root,
        &[(
            "main",
            r#"{"id":"root","type":"block","content":{"mod":"new"}}"#,
        )],
    )
    .unwrap();
    assert!(
        std::fs::read_to_string(dir.join("main.json"))
            .unwrap()
            .contains("new")
    );
    let aside = dir.join(format!("main.json.before-{}", env!("CARGO_PKG_VERSION")));
    assert!(std::fs::read_to_string(aside).unwrap().contains("old"));
    assert!(!dir.join("main-edited.json").exists());
    assert!(
        recovered.is_empty(),
        "no toast for a file nobody can say was edited"
    );
}

#[test]
fn layouts_restore_preserve_edits_clicks_and_drop_only_untouched() {
    let scratch = crate::test_home();
    let root = scratch.path();
    let dir = root.join("layouts");
    sync_layouts(root, &[("a", "a1"), ("b", "b1"), ("c", "c1")]).unwrap();
    std::fs::create_dir_all(dir.join(".state")).unwrap();
    std::fs::write(dir.join(".state/a.json"), "clicks").unwrap();
    std::fs::write(dir.join("a.json"), "mine").unwrap();
    std::fs::write(dir.join("b.json"), "kept").unwrap();
    let recovered = sync_layouts(root, &[("a", "a2")]).unwrap();
    assert_eq!(recovered, ["a-edited"]);
    assert_eq!(std::fs::read_to_string(dir.join("a.json")).unwrap(), "a2");
    assert_eq!(
        std::fs::read_to_string(dir.join("a-edited.json")).unwrap(),
        "mine"
    );
    assert_eq!(std::fs::read_to_string(dir.join("b.json")).unwrap(), "kept");
    assert!(!dir.join("c.json").exists());
    assert_eq!(
        std::fs::read_to_string(dir.join(".state/a.json")).unwrap(),
        "clicks"
    );
    std::fs::write(dir.join("a.json"), "again").unwrap();
    sync_layouts(root, &[("a", "a2")]).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("a-edited-2.json")).unwrap(),
        "again"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("a-edited.json")).unwrap(),
        "mine"
    );
    std::fs::remove_file(dir.join("a.json")).unwrap();
    sync_layouts(root, &[("a", "a3")]).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("a.json")).unwrap(), "a3");
}

#[test]
fn managed_addons_upgrade_without_claiming_opt_ins_or_deleting_personal_files() {
    let scratch = crate::test_home();
    let root = scratch.path();
    let mods = root.join("mods");
    let record = root.join("installed-addons.json");
    let write = |path: &str, data: &str| {
        let path = mods.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    };
    let read = |path: &str| std::fs::read_to_string(mods.join(path)).unwrap();
    write("whistle/main.js", "opt-in");
    write("nix-space-edit/main.js", "personal");
    let v1: &[(&str, &[u8])] = &[
        ("nix-whistle/main.js", b"1"),
        ("nix-space-edit/main.js", b"1"),
        ("nix-whistle-ui/main.js", b"1"),
        ("ci-dash/main.js", b"1"),
        ("recap/main.js", b"1"),
    ];
    Bundle::Addon.sync(&mods, &record, v1).unwrap();
    let mut previous: Installed = serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
    previous.insert("../outside".into(), previous["recap"].clone());
    std::fs::write(&record, serde_json::to_string(&previous).unwrap()).unwrap();
    write("../outside/main.js", "1");
    write("nix-whistle/.local", "hidden");
    write("ci-dash/local.txt", "keep");
    let v2: &[(&str, &[u8])] = &[
        ("nix-whistle/main.js", b"2"),
        ("nix-space-edit/main.js", b"2"),
        ("nix-whistle-ui/main.js", b"2"),
    ];
    Bundle::Addon.sync(&mods, &record, v2).unwrap();
    Bundle::Default
        .sync(&mods, &root.join("installed.json"), &[])
        .unwrap();
    assert_eq!(read("../outside/main.js"), "1");
    assert_eq!(read("whistle/main.js"), "opt-in");
    assert_eq!(read("nix-space-edit/main.js"), "personal");
    assert_eq!(read("nix-whistle/main.js"), "1");
    assert_eq!(read("nix-whistle/.local"), "hidden");
    assert_eq!(read("nix-whistle-ui/main.js"), "2");
    assert_eq!(read("ci-dash/local.txt"), "keep");
    assert!(!mods.join("recap").exists());
    let installed: Installed = serde_json::from_slice(&std::fs::read(record).unwrap()).unwrap();
    assert!(!installed.contains_key("nix-space-edit") && !installed.contains_key("ci-dash"));
}

#[test]
fn default_mods_restore_shipped_and_move_edits_to_clones() {
    let scratch = crate::test_home();
    let root = scratch.path();
    let (mods, record) = (root.join("mods"), root.join("installed.json"));
    let read = |p: &str| std::fs::read_to_string(mods.join(p)).unwrap_or_default();

    let v1: &[(&str, &[u8])] = &[
        ("a/main.js", b"a1"),
        ("a/old.js", b"x"),
        ("b/main.js", b"b1"),
        ("c/main.js", b"c1"),
    ];
    Bundle::Default.sync(&mods, &record, v1).unwrap();
    assert_eq!(read("a/main.js"), "a1");
    let before = std::fs::metadata(mods.join("a/main.js"))
        .unwrap()
        .modified()
        .unwrap();
    Bundle::Default.sync(&mods, &record, v1).unwrap();
    assert_eq!(
        std::fs::metadata(mods.join("a/main.js"))
            .unwrap()
            .modified()
            .unwrap(),
        before,
        "untouched mods are not rewritten"
    );

    std::fs::write(mods.join("b/main.js"), "mine").unwrap();
    std::fs::remove_dir_all(mods.join("c")).unwrap();
    let v2: &[(&str, &[u8])] = &[
        ("a/main.js", b"a2"),
        ("b/main.js", b"b2"),
        ("c/main.js", b"c2"),
    ];
    Bundle::Default.sync(&mods, &record, v2).unwrap();
    assert_eq!(read("a/main.js"), "a2", "untouched mods update");
    assert!(
        !mods.join("a/old.js").exists(),
        "files the update dropped go"
    );
    assert_eq!(read("b/main.js"), "b2", "edited mods are restored");
    assert_eq!(read("b-edited/main.js"), "mine", "edits become a clone");
    assert_eq!(read("c/main.js"), "c2", "deleted mods are restored");
    std::fs::write(mods.join("b/main.js"), "changed again").unwrap();

    // No longer shipped: untouched ones go, edited ones stay, and so do
    // ones someone added a file to.
    let v3: &[(&str, &[u8])] = &[("c/main.js", b"c2"), ("d/main.js", b"d1")];
    Bundle::Default.sync(&mods, &record, v3).unwrap();
    std::fs::write(mods.join("d/notes.md"), "my notes").unwrap();
    let v4: &[(&str, &[u8])] = &[("c/main.js", b"c2")];
    Bundle::Default.sync(&mods, &record, v4).unwrap();
    assert!(!mods.join("a").exists(), "untouched dropped defaults go");
    assert_eq!(
        read("b/main.js"),
        "changed again",
        "edited dropped defaults stay"
    );
    assert_eq!(read("b-edited/main.js"), "mine", "clones stay untouched");
    assert_eq!(
        read("d/notes.md"),
        "my notes",
        "a dropped default with an added file stays"
    );
}
#[test]
fn upgrading_an_open_utility_keeps_existing_tools_and_closes_retired_ones() {
    let old: Node = serde_json::from_value(
        json!({ "id":"panel", "type":"column", "hidden":true, "children":[
            { "id":"panel-body", "type":"stack", "active":"files", "children":[
                { "id":"files", "type":"block", "content":{"mod":"files"} },
                { "id":"changes", "type":"block", "content":{"mod":"changes"} },
                { "id":"tasks", "type":"block", "content":{"mod":"tasks"} }
            ] }
        ] }),
    )
    .unwrap();
    let new = main_layout();
    for selection in ["files", "changes", "tasks"] {
        let mut shown = old.clone();
        shown.hidden = false;
        shown.select("panel-body", selection);
        let mut state = State::between(&old, &shown);
        state.file = serde_json::to_value(&old).ok();
        state.forget_since_saved(&new);
        let mut restored = new.clone();
        state.apply(&mut restored);
        assert_eq!(restored.find("panel").unwrap().hidden, selection != "tasks");
        if selection == "tasks" {
            assert_eq!(
                restored
                    .find("panel-body")
                    .unwrap()
                    .active_child()
                    .unwrap()
                    .id,
                selection
            );
        }
    }
}

#[test]
fn shipped_layouts_name_every_node() {
    fn missing(v: &Value, at: &str, out: &mut Vec<String>) {
        if v.get("id")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            out.push(at.to_owned());
        }
        for (k, list) in [
            ("children", v.get("children")),
            ("floating", v.get("floating")),
        ] {
            for (i, c) in list
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
            {
                missing(c, &format!("{at}/{k}[{i}]"), out);
            }
        }
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("defaults/layouts");
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let mut out = vec![];
        missing(&v, "root", &mut out);
        assert!(
            out.is_empty(),
            "{}: nodes without an id: {out:?}",
            path.display()
        );
    }
}
