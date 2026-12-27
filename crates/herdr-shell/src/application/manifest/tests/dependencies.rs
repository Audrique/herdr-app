use super::*;
use serde_json::{Value, json};

fn parse(name: &str, dependency: Value) -> Result<Manifest, ManifestError> {
    Manifest::parse(
        &json!({
            "id":"com.example.third-party-ui",
            "name":"Test","entry":"main.js",
            "dependencies":{(name):dependency}
        })
        .to_string(),
    )
}

#[test]
fn explicit_selectors_choose_the_namespace_and_entry() {
    let https = "https://github.com/huacnlee/omarchy-ui";
    let ssh = "ssh://git@example.com/omarchy-ui.git";
    for (spec, remote, reference, entry) in [
        (
            json!({"git":https,"branch":"main"}),
            https,
            "refs/heads/main",
            "index.js",
        ),
        (
            json!({"git":ssh,"tag":"v1.2.0","entry":"src/public.js"}),
            ssh,
            "refs/tags/v1.2.0",
            "src/public.js",
        ),
    ] {
        let manifest = parse("omarchy-ui", spec).unwrap();
        let dep = &manifest.dependencies()["omarchy-ui"];
        assert_eq!(
            (dep.git(), dep.reference(), dep.entry()),
            (remote, reference, Some(entry))
        );
    }
}

#[test]
fn string_dependencies_use_package_main_and_default_to_remote_head_or_github_main() {
    let https = "https://github.com/huacnlee/omarchy-ui";
    let commit = "0123456789abcdef0123456789abcdef01234567";
    for (source, reference) in [
        (https, "HEAD"),
        ("https://github.com/huacnlee/omarchy-ui#main", "main"),
        ("https://github.com/huacnlee/omarchy-ui#v1.2.0", "v1.2.0"),
        (&format!("{https}#{commit}"), commit),
        ("huacnlee/omarchy-ui", "main"),
        ("huacnlee/omarchy-ui#stable", "stable"),
    ] {
        let manifest = parse("omarchy-ui", json!(source)).unwrap();
        let dep = &manifest.dependencies()["omarchy-ui"];
        assert_eq!(
            (dep.git(), dep.reference(), dep.entry()),
            (https, reference, None)
        );
    }
}

#[test]
fn malformed_or_ambiguous_git_dependency_strings_are_rejected() {
    for source in [
        "huacnlee",
        "/omarchy-ui",
        "huacnlee/",
        "huacnlee/omarchy-ui/extra",
        "huacnlee//omarchy-ui",
        "huacnlee/omarchy-ui#",
        "https://github.com/huacnlee/omarchy-ui#",
        "not a git dependency",
    ] {
        let error = parse("omarchy-ui", json!(source)).unwrap_err();
        assert!(
            error.to_string().contains("Git URL")
                || error.to_string().contains("owner/repository")
                || error.to_string().contains("Git ref"),
            "`{source}` produced an unclear error: {error:#}"
        );
    }
}

#[test]
fn a_manifest_rejects_ambiguous_refs_and_escaping_entries_with_the_dependency_name() {
    for (spec, expected) in [
        (
            json!({"git":"remote","branch":"main","tag":"v1"}),
            "either `branch` or `tag`",
        ),
        (json!({"git":"remote","tag":" "}), "non-empty"),
        (
            json!({"git":"remote","tag":"v1","entry":"../private.js"}),
            "path inside the Git repository",
        ),
        (
            json!({"git":"remote","branch":"main:refs/heads/injected"}),
            "valid Git ref name",
        ),
        (json!({"git":" ","branch":"main"}), "must not be empty"),
    ] {
        let error = parse("omarchy-ui", spec).unwrap_err().to_string();
        assert!(
            error.contains("omarchy-ui") && error.contains(expected),
            "{error}"
        );
    }
}

#[test]
fn names_must_be_bare_and_cannot_shadow_runtime_modules() {
    for name in [
        "",
        "/tmp",
        "../ui",
        "@scope/./ui",
        "a//b",
        "ui/..",
        "ui\\b",
        "ui\ncontrol",
    ] {
        let error = parse(name, json!("example/ui")).unwrap_err().to_string();
        assert!(error.contains("bare module name"), "{error}");
    }
    let error = parse("gpui-kit", json!("example/ui")).unwrap_err();
    assert!(error.to_string().contains("reserved by gpui-shell"));
}
