use super::*;

#[gpui::test]
fn settings_only_offer_alerts_and_machines(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for section in [
        "alerts", "machines", "look", "keyboard", "privacy", "updates",
    ] {
        let mut p = props();
        p["section"] = json!(section);
        let tree = describe(cx, &staged, "frame/settings", true, p, None).unwrap();
        assert!(
            tree.contains("Alerts") && tree.contains("Machines"),
            "{tree}"
        );
        let expected = if section == "machines" {
            "This computer"
        } else {
            "Play sounds"
        };
        assert!(tree.contains(expected), "{tree}");
        for removed in [
            "Look",
            "Updates",
            "Keyboard",
            "Privacy",
            "Theme",
            "Check for updates",
        ] {
            assert!(!tree.contains(&format!("text {removed:?}")), "{tree}");
        }
    }
}

fn windows_settings() -> BTreeMap<String, Value> {
    let mut p = props();
    p["section"] = json!("machines");
    let mut values = fixture(true, p);
    values.get_mut("window").unwrap()["platform"] = json!("windows");
    values
}

fn settled_settings(cx: &mut TestAppContext, staged: &Staged, setup: &str) -> String {
    let values = windows_settings();
    let calls = Rc::new(RefCell::new(Calls::default()));
    let policy = Policy::new()
        .with_host_module(fixture_module(values, calls.clone()))
        .unwrap();
    let root = staged.wrapper("frame/settings", setup);
    let window = cx.add_window(|_, _| Empty);
    let mut session = window
        .update(cx, |_, window, cx| {
            DescriptionSession::load(
                ShellRuntime::new_isolated().unwrap(),
                root,
                policy,
                window,
                cx,
            )
            .unwrap()
        })
        .unwrap();
    cx.run_until_parked();
    let tree = window
        .update(cx, |_, window, cx| {
            let tree = session.describe(window, cx).unwrap();
            window.remove_window();
            tree
        })
        .unwrap();
    assert!(
        calls.borrow().unexpected.is_empty(),
        "{:?}",
        calls.borrow().unexpected
    );
    tree
}

#[gpui::test]
fn settings_machines_shows_wsl_distros_on_windows(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let tree = settled_settings(
        cx,
        &staged,
        "cx.spawn(async (cx) => { await this.devices.wsl.load(); this.devices.wsl.select('Debian', cx); });",
    );
    assert!(
        tree.contains("st-wsl-button"),
        "WSL dropdown button must render on This computer: {tree}"
    );
    assert!(
        tree.contains("Restart to switch to Debian"),
        "the chosen distro must be saved and offered a restart: {tree}"
    );

    assert!(
        tree.contains("st-wsl-restart"),
        "the pending choice must offer Restart: {tree}"
    );

    let dropdown = settled_settings(cx, &staged, "this.devices.wsl.open = true;");
    assert!(
        dropdown.contains("Popup \"st-wsl-popover\"")
            && dropdown.contains("@trigger")
            && dropdown.contains("@content"),
        "dropdown must open in an anchored Popup attached to its trigger button: {dropdown}"
    );
    assert!(
        dropdown.contains("st-wsl-list"),
        "dropdown list must render when open: {dropdown}"
    );
    let list_line = dropdown
        .lines()
        .find(|l| l.contains("st-wsl-list"))
        .unwrap();
    assert!(
        !list_line.contains(".w_full"),
        "dropdown popover must not stretch w_full: {list_line}"
    );
    assert!(
        dropdown.contains("st-wsl-windows"),
        "Windows option must render: {dropdown}"
    );
    assert!(
        dropdown.contains("st-wsl-Ubuntu") && dropdown.contains("Ubuntu (WSL)"),
        "Ubuntu (WSL) option must render: {dropdown}"
    );
    assert!(
        dropdown.contains("st-wsl-Debian") && dropdown.contains("Debian (WSL)"),
        "Debian (WSL) option must render: {dropdown}"
    );
    assert!(
        !dropdown.contains("docker-desktop"),
        "docker-desktop must be filtered out: {dropdown}"
    );

    let pending = describe_with_values(
        cx,
        &staged,
        "frame/settings",
        windows_settings(),
        Some("this.devices.wsl.distros = ['Ubuntu']; this.store.person.wsl = 'Ubuntu';"),
    )
    .unwrap();
    assert!(
        pending.contains("Restart to switch to Ubuntu"),
        "pending distro must be explicit: {pending}"
    );
    assert!(
        pending.contains("st-wsl-button") && pending.contains("Ubuntu (WSL)"),
        "selector must show the saved choice: {pending}"
    );
    assert!(
        pending.contains("Connected · Restart to switch to Ubuntu"),
        "active connection must remain visible: {pending}"
    );
    let mut local_lines = pending
        .lines()
        .skip_while(|line| !line.contains("st-local-machine"));
    let local_row = local_lines.next().expect("This computer row");
    let indent = local_row.len() - local_row.trim_start().len();
    let local = local_lines
        .take_while(|line| line.len() - line.trim_start().len() > indent)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        local.contains(".w[Number(7.0)] .h[Number(7.0)]"),
        "This computer's status dot must remain visible: {local}"
    );
}

#[gpui::test]
fn settings_wsl_list_error_keeps_selected_or_active_picker(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for active in [false, true] {
        let mut p = props();
        p["section"] = json!("machines");
        let mut values = fixture(true, p);
        values.get_mut("window").unwrap()["platform"] = json!("windows");
        values.get_mut("settings").unwrap()["wsl"] =
            if active { json!("Ubuntu") } else { Value::Null };
        let setup = format!(
            "this.devices.wsl.distros = []; this.store.person.wsl = {}; this.devices.wsl.error = \"Couldn't list WSL distros: unavailable\";",
            if active { "null" } else { "'Ubuntu'" }
        );
        let tree =
            describe_with_values(cx, &staged, "frame/settings", values, Some(&setup)).unwrap();
        assert!(
            tree.contains("Couldn't list WSL distros: unavailable"),
            "list failure must be visible: {tree}"
        );
        assert!(
            tree.contains("st-wsl-button"),
            "selected or active WSL must keep the picker: {tree}"
        );
    }
}

#[gpui::test]
fn settings_wsl_distinguishes_active_and_pending_distros(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let mut p = props();
    p["section"] = json!("machines");
    let mut values = fixture(true, p);
    values.get_mut("window").unwrap()["platform"] = json!("windows");
    values.get_mut("settings").unwrap()["wsl"] = json!("Ubuntu");
    let tree = describe_with_values(
        cx,
        &staged,
        "frame/settings",
        values,
        Some("this.devices.wsl.distros = ['Ubuntu', 'Debian']; this.store.person.wsl = 'Debian';"),
    )
    .unwrap();
    assert!(
        tree.contains("WSL (Ubuntu)"),
        "active distro remains Ubuntu until restart: {tree}"
    );
    assert!(
        tree.contains("Restart to switch to Debian"),
        "pending distro must be explicit even before core version arrives: {tree}"
    );
    assert!(
        tree.contains("st-wsl-restart"),
        "restart must not depend on the core version check: {tree}"
    );
}
