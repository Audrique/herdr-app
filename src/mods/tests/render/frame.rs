use super::*;

#[gpui::test]
fn herdr_sidebar_renders_its_lists_and_menus(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for (props, expected) in [
        (json!({"part":"spaces"}), "Spaces"),
        (json!({"part":"agents"}), "Agents"),
        (json!({"part":"top"}), "sheet-sidebar-toggle"),
        (json!({"part":"foot"}), "This computer"),
        (json!({"menu":"machines"}), "Manage machines"),
        (json!({"menu":"sort"}), "Grouped by space"),
        (json!({"menu":"space","space":"s1"}), "Close"),
    ] {
        let mut values = fixture(true, props);
        values.insert("checking".into(), json!(true));
        let tree = describe_with_values(cx, &staged, "mods/sheet-side", values, None).unwrap();
        assert!(tree.contains(expected), "{tree}");
    }
}

/// A mod's localStorage write lands on the executor; one that lands after the
/// staged folder's drop recreates it, and the folder outlives the test.

#[gpui::test]
fn herdr_tabs_keep_window_controls_and_the_active_tab_in_narrow_windows(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for platform in ["linux", "windows"] {
        for (width, sidebar, panels) in [
            (640, 268, true),
            (530, 268, false),
            (420, 268, false),
            (420, 44, true),
        ] {
            let mut values = fixture(true, props());
            values.insert("checking".into(), json!(true));
            values.insert(
                "window".into(),
                json!({"platform":platform,"buttons":true,"maximized":true}),
            );
            values.get_mut("settings").unwrap()["zoom"] = json!(1.6);
            values.get_mut("layout").unwrap()["children"][0]["size"]["px"] = json!(sidebar);
            let setup = format!("this.rowWidth = {} * 1.6;", width - sidebar);
            let tree =
                describe_with_values(cx, &staged, "mods/sheet-tabs", values, Some(&setup)).unwrap();
            for visible in [
                "tab-tab1",
                "tab-new",
                "win-min.svg",
                "win-restore.svg",
                "win-close.svg",
            ] {
                assert!(
                    tree.contains(visible),
                    "{platform}, {width}, {sidebar}: {tree}"
                );
            }
            assert!(
                !tree.contains("panel-files") && !tree.contains("panel-changes"),
                "{tree}"
            );
            for icon in ["clock", "automation"] {
                assert_eq!(
                    tree.contains(&format!("mods/workspace-chrome/{icon}.svg")),
                    panels,
                    "{tree}"
                );
            }
            assert_eq!(
                tree.contains("mods/workspace-chrome/prs.svg"),
                panels,
                "{tree}"
            );
        }
    }
}

#[gpui::test]
fn herdr_tabs_clear_the_native_traffic_lights_on_a_rail(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for (fullscreen, sidebar, inset) in [(false, 44, 32), (false, 268, 11), (true, 44, 11)] {
        let mut values = fixture(true, props());
        values.insert("checking".into(), json!(true));
        values.insert(
            "window".into(),
            json!({"platform":"macos","titlebar":"none","fullscreen":fullscreen,"buttons":false}),
        );
        values.get_mut("layout").unwrap()["children"][0]["size"]["px"] = json!(sidebar);
        let tree = describe_with_values(cx, &staged, "mods/sheet-tabs", values, None).unwrap();
        assert!(
            tree.lines()
                .next()
                .unwrap()
                .contains(&format!(".pl[Number({inset}.0)]")),
            "{tree}"
        );
        assert!(!tree.contains("mods/tabs/win-"), "{tree}");
    }
}

#[gpui::test]
fn windows_tab_buttons_use_matching_vector_icons(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for platform in ["windows", "linux"] {
        for maximized in [false, true] {
            let mut values = fixture(true, props());
            values.insert(
                "window".into(),
                json!({"platform":platform,"buttons":true,"maximized":maximized}),
            );
            let tree = describe_with_values(cx, &staged, "mods/sheet-tabs", values, None).unwrap();
            for icon in [
                "win-min.svg",
                if maximized {
                    "win-restore.svg"
                } else {
                    "win-max.svg"
                },
                "win-close.svg",
            ] {
                assert!(tree.contains(icon), "missing {icon}: {tree}");
            }
        }
    }
}

#[gpui::test]
fn confirm_dialog_background_follows_the_frame_corners(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let mut p = props();
    p["title"] = json!("Close space?");
    p["command"] = json!({"name": "space.close", "args": {"id": "s1"}});
    let tree = describe(cx, &staged, "mods/confirm", true, p, None).unwrap();
    let root = tree
        .lines()
        .find(|l| l.contains(":id[Str(\"confirm\")]"))
        .unwrap();
    assert!(
        root.contains(".rounded[Number(8.0)]"),
        "the dialog background must follow the frame's corners: {root}"
    );
}

#[gpui::test]
fn long_space_names_use_the_sidebar_width(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let name = "quarterly infrastructure cost review";
    let mut values = fixture(true, props());
    let spaces = values.get_mut("spaces").unwrap().as_array_mut().unwrap();
    spaces[0]["name"] = json!(name);
    values.insert("checking".into(), json!(true));
    let tree = describe_with_values(cx, &staged, "mods/sheet-side", values, None).unwrap();
    let lines: Vec<&str> = tree.lines().collect();
    let text = lines
        .iter()
        .position(|l| l.contains(&format!("text {name:?}")))
        .unwrap();
    let label = lines[text - 1];
    assert!(
        !label.contains(".max_w"),
        "a wider sidebar must show more of the name: {label}"
    );
    assert!(
        !label.contains(".flex_shrink[Number(0.0)]"),
        "the name must give way when the row is full: {label}"
    );
    assert!(
        label.contains(".min_w[Number(0.0)]") && label.contains(".truncate"),
        "the name must truncate within the available width: {label}"
    );
}

#[gpui::test]
fn picker_scrolls_the_selection_into_view(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let mut values = fixture(true, props());
    let tabs: Vec<Value> = (1..=12)
        .map(|i| json!({"id":format!("tab{i}"),"index":i,"name":format!("Task {i}"),"active":i==1,"status":"done","panes":1,"zoomed":false,"settled":false,"settled_at":null,"changed_at":null,"working_since":null}))
        .collect();
    values.insert("spaces".into(), json!([
        {"id":"s1","index":1,"name":"Local","folder":"/fixture/project","machine":null,"branch":"main","active":true,"status":"working","tabs":tabs}
    ]));
    // Selecting the last row (with the arrows) must scroll it into the visible 320px.
    let tree = describe_with_values(
        cx,
        &staged,
        "mods/picker",
        values,
        Some("this.at = 999; cx.notify();"),
    )
    .unwrap();
    let top = tree
        .lines()
        .find(|l| l.contains("pk-space-here"))
        .unwrap_or_else(|| panic!("selected row missing: {tree}"));
    let px: f64 = top
        .split(".top[Number(")
        .nth(1)
        .unwrap_or_else(|| panic!("selected row must be placed inside the scrolled list: {tree}"))
        .split(")")
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        px <= 320.0 - 32.0,
        "selected row at {px}px is below the visible list: {tree}"
    );
}
