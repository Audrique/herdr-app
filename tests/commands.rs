use std::{path::Path, process::Command};

fn desktop(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_herdr-app"));
    command
        .current_dir(root)
        .env("HOME", root)
        .env("USERPROFILE", root)
        .env("HERDR_APP_HOME", root.join("home"))
        .env("HC_SESSION", format!("mod-check-{}", std::process::id()))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_STATE_HOME", root.join("state"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("APPDATA", root.join("appdata"))
        .env_remove("HC_SOCKET")
        .env_remove("HC_TERMINAL_ID")
        .env_remove("HC_TERMINAL_SOCKET")
        .env_remove("HC_SCOPE");
    command
}

#[test]
fn mod_help_and_version_use_desktop_identity_before_any_setup() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    for command in ["check", "types"] {
        let output = desktop(root)
            .args([command, "--bad", "--help"])
            .output()
            .unwrap();
        assert!(output.status.success());
        let help = String::from_utf8(output.stdout).unwrap();
        assert!(
            help.contains(&format!("Usage: herdr-app {command} ")),
            "{help}"
        );
        assert_eq!(help.contains("--print-spec"), command == "check");
        assert!(
            !help.contains("gpui-shell") && !help.contains("--watch") && !help.contains("--dev")
        );

        let output = desktop(root).args([command, "-V"]).output().unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().trim(),
            concat!("herdr-app ", env!("CARGO_PKG_VERSION"))
        );
    }
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 0);
}

#[test]
fn mod_usage_errors_are_distinct_from_a_failed_check() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    for (args, reason) in [
        (&["check"][..], "expected a mod folder"),
        (&["types"], "expected a mod folder"),
        (&["check", "one", "two"], "two"),
        (&["types", "--print-spec", "mod"], "--print-spec"),
        (&["check", "--dev", "mod"], "--dev"),
        (&["types", "mod", "--watch"], "--watch"),
    ] {
        let output = desktop(root).args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(
            error.contains(reason) && error.contains("Usage: herdr-app"),
            "{error}"
        );
    }
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 0);
    let output = desktop(root).args(["check", "missing"]).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("missing"));
}

#[test]
fn types_writes_the_desktop_api_and_preserves_existing_editor_settings() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let directory = root.join("types");
    std::fs::create_dir(&directory).unwrap();
    let config = directory.join("jsconfig.json");
    std::fs::write(&config, "{ \"include\": [] }").unwrap();
    let output = desktop(root).args(["types", "types"]).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let types = std::fs::read_to_string(directory.join("gpui-kit.d.ts")).unwrap();
    assert!(types.contains(r#"declare module "herdr""#));
    assert!(types.contains(r#"declare module "gpui-kit""#));
    assert_eq!(
        std::fs::read_to_string(config).unwrap(),
        "{ \"include\": [] }"
    );
    assert!(!root.join("home").exists());
}

#[test]
fn link_only_checks_accept_a_folder_or_entry_and_need_no_window() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let directory = root.join("check");
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(
        directory.join("link.js"),
        "throw new Error('module ran'); export function handleLink() {}",
    )
    .unwrap();
    for args in [
        ["check", "check", "--print-spec"],
        ["check", "--print-spec", "check/link.js"],
    ] {
        let output = desktop(root).args(args).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("check passed:"));
    }
    let output = desktop(&directory)
        .args(["check", "link.js"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!root.join("home").exists());
}

#[test]
fn a_link_handler_does_not_hide_a_missing_view_entry() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    std::fs::write(root.join("link.js"), "export function handleLink() {}").unwrap();
    std::fs::write(
        root.join("gpui-shell.json"),
        r#"{"id":"com.example.probe","name":"Probe","entry":"view.js"}"#,
    )
    .unwrap();
    for target in [".", "link.js"] {
        let output = desktop(root).args(["check", target]).output().unwrap();
        assert_eq!(output.status.code(), Some(1));
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains("no `view.js`"), "{error}");
        assert!(!String::from_utf8_lossy(&output.stdout).contains("check passed"));
    }
}

#[test]
#[ignore = "requires a native desktop; run cargo test --test commands check_keeps_shared_state_transient -- --ignored"]
fn check_keeps_shared_state_transient() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let home = root.join("home");
    let module = root.join("mod");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&module).unwrap();
    std::fs::write(
        module.join("main.js"),
        r#"
import { View, div } from "gpui-kit";
import { shared, setShared } from "herdr";
export default class Probe extends View {
  init() {
    if (shared("sentinel") !== null) throw new Error("read desktop state");
    setShared("probe", "x".repeat(1000000));
    if (shared("probe").length !== 1000000) throw new Error("shared round trip failed");
  }
  render() { return div(); }
}
"#,
    )
    .unwrap();
    let path = home.join("shared.json");
    for original in [Some("{\"sentinel\":true}"), Some("broken json"), None] {
        if let Some(text) = original {
            std::fs::write(&path, text).unwrap();
        }
        let output = desktop(root).arg("check").arg(&module).output().unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(std::fs::read_to_string(&path).ok().as_deref(), original);
        assert_eq!(
            std::fs::read_dir(&home).unwrap().count(),
            usize::from(original.is_some())
        );
        if original.is_some() {
            std::fs::remove_file(&path).unwrap();
        }
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires a Windows desktop and HERDR_TEST_WSL_DISTRO naming an installed distribution"]
fn check_uses_the_selected_guest_home() {
    let distro = std::env::var("HERDR_TEST_WSL_DISTRO").unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let home = root.join("home");
    let module = root.join("mod");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&module).unwrap();
    std::fs::write(
        home.join("settings.json"),
        serde_json::json!({ "wsl": distro }).to_string(),
    )
    .unwrap();
    std::fs::write(module.join("main.js"), r#"
import { View, div } from "gpui-kit";
import { home, settings } from "herdr";
export default class Probe extends View {
  init() {
    if (!settings().wsl || !home().startsWith("/")) throw new Error("check did not enter the selected guest");
  }
  render() { return div(); }
}
"#).unwrap();
    let output = desktop(root).arg("check").arg(&module).output().unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(windows)]
fn check_rejects_wsl(distro: &str) -> String {
    let scratch = tempfile::tempdir().unwrap();
    let home = scratch.path().join("home");
    let module = home.join("mod");
    std::fs::create_dir_all(&module).unwrap();
    std::fs::write(
        home.join("settings.json"),
        serde_json::json!({ "wsl": distro }).to_string(),
    )
    .unwrap();
    // This link-only mod would pass without a desktop if the checker ignored discovery failure.
    std::fs::write(
        module.join("link.js"),
        "export function handleLink() { return false; }",
    )
    .unwrap();
    let output = desktop(scratch.path())
        .arg("check")
        .arg(module)
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    String::from_utf8(output.stderr).unwrap()
}

#[cfg(windows)]
#[test]
fn check_stops_before_loading_a_mod_if_its_distro_is_unreachable() {
    let error = check_rejects_wsl(&format!("HerdrMissingTest-{}", std::process::id()));
    assert!(
        error.contains("herdr-app check:") && error.contains("WSL"),
        "{error}"
    );
}

#[cfg(windows)]
#[test]
#[ignore = "requires HERDR_TEST_WSL_CORELESS_DISTRO naming an installed distribution without a guest core"]
fn check_stops_before_loading_a_mod_if_no_guest_core_was_validated() {
    let error = check_rejects_wsl(&std::env::var("HERDR_TEST_WSL_CORELESS_DISTRO").unwrap());
    assert!(error.contains("No guest herdr-core"), "{error}");
}

#[test]
fn commands_need_no_window_or_app_home() {
    let scratch = tempfile::tempdir().unwrap();
    let home = scratch.path().join("home");
    let output = desktop(scratch.path()).arg("commands").output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let commands: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let commands = commands.as_array().unwrap();
    assert!(!commands.is_empty());
    assert!(commands.iter().any(|c| c["name"] == "pane.split"));
    for command in commands {
        assert!(command["name"].is_string());
        assert!(command["about"].is_string());
        assert!(command["args"].is_array());
    }
    assert!(
        !home.exists(),
        "listing commands must not initialize an app home"
    );
}

#[test]
fn check_stops_before_loading_a_view_if_storage_setup_fails() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let blocker = root.join("data");
    std::fs::write(&blocker, "keep").unwrap();
    std::fs::write(root.join("main.js"), "throw new Error('module ran');").unwrap();
    let output = desktop(root).args(["check", "."]).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("cannot create mod storage"), "{error}");
    assert!(!error.contains("module ran"), "{error}");
    assert_eq!(std::fs::read_to_string(blocker).unwrap(), "keep");
}
