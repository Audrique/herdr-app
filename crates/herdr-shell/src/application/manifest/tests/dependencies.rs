use super::*;
#[test]
fn a_manifest_accepts_the_omarchy_ui_https_remote_without_dot_git() {
    let source = r#"{
        "id": "com.example.third-party-ui",
        "name": "Third-party UI",
        "entry": "main.js",
        "dependencies": {
            "omarchy-ui": {
                "git": "https://github.com/huacnlee/omarchy-ui",
                "branch": "main"
            }
        }
    }"#;

    let manifest = Manifest::parse(source).expect("a branch-pinned Git dependency should parse");
    let dependency = &manifest.dependencies()["omarchy-ui"];
    assert_eq!(dependency.git(), "https://github.com/huacnlee/omarchy-ui");
    assert_eq!(dependency.branch(), Some("main"));
    assert_eq!(dependency.tag(), None);
    assert_eq!(dependency.entry(), "index.js");
}

#[test]
fn a_manifest_accepts_git_dependency_strings() {
    for (source, expected_git, expected_reference) in [
        (
            "https://github.com/huacnlee/omarchy-ui#main",
            "https://github.com/huacnlee/omarchy-ui",
            Some("main"),
        ),
        (
            "https://github.com/huacnlee/omarchy-ui#v1.2.0",
            "https://github.com/huacnlee/omarchy-ui",
            Some("v1.2.0"),
        ),
        (
            "https://github.com/huacnlee/omarchy-ui#0123456789abcdef0123456789abcdef01234567",
            "https://github.com/huacnlee/omarchy-ui",
            Some("0123456789abcdef0123456789abcdef01234567"),
        ),
        (
            "https://github.com/huacnlee/omarchy-ui",
            "https://github.com/huacnlee/omarchy-ui",
            None,
        ),
    ] {
        let manifest = Manifest::parse(&format!(
            r#"{{
                "id": "com.example.third-party-ui",
                "name": "Third-party UI",
                "entry": "main.js",
                "dependencies": {{ "omarchy-ui": {} }}
            }}"#,
            serde_json::to_string(source).expect("dependency as JSON")
        ))
        .expect("a Git dependency string should parse");
        let dependency = &manifest.dependencies()["omarchy-ui"];

        assert_eq!(dependency.git(), expected_git);
        assert_eq!(dependency.reference(), expected_reference);
        assert!(dependency.uses_package_entry());
    }
}

#[test]
fn github_shorthand_expands_to_an_https_remote_and_defaults_to_main() {
    for (source, expected_reference) in [
        ("huacnlee/omarchy-ui", "main"),
        ("huacnlee/omarchy-ui#stable", "stable"),
    ] {
        let manifest = Manifest::parse(&format!(
            r#"{{
                "id": "com.example.third-party-ui",
                "name": "Third-party UI",
                "entry": "main.js",
                "dependencies": {{ "omarchy-ui": {} }}
            }}"#,
            serde_json::to_string(source).expect("dependency as JSON")
        ))
        .expect("strict GitHub shorthand should parse");
        let dependency = &manifest.dependencies()["omarchy-ui"];

        assert_eq!(dependency.git(), "https://github.com/huacnlee/omarchy-ui");
        assert_eq!(dependency.reference(), Some(expected_reference));
        assert!(dependency.uses_package_entry());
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
        let error = Manifest::parse(&format!(
            r#"{{
                "id": "com.example.third-party-ui",
                "name": "Third-party UI",
                "entry": "main.js",
                "dependencies": {{ "omarchy-ui": {} }}
            }}"#,
            serde_json::to_string(source).expect("dependency as JSON")
        ))
        .expect_err("malformed string syntax must not select an unintended repository");

        assert!(
            error.to_string().contains("Git URL")
                || error.to_string().contains("owner/repository")
                || error.to_string().contains("Git ref"),
            "`{source}` produced an unclear error: {error:#}"
        );
    }
}

#[test]
fn object_git_dependencies_keep_their_explicit_selector_and_entry_contract() {
    let source = r#"{
        "id": "com.example.third-party-ui",
        "name": "Third-party UI",
        "entry": "main.js",
        "dependencies": {
            "omarchy-ui": {
                "git": "https://github.com/huacnlee/omarchy-ui",
                "tag": "v1.2.0",
                "entry": "src/public.js"
            }
        }
    }"#;

    let manifest = Manifest::parse(source).expect("the legacy object form should parse");
    let dependency = &manifest.dependencies()["omarchy-ui"];

    assert_eq!(dependency.branch(), None);
    assert_eq!(dependency.tag(), Some("v1.2.0"));
    assert_eq!(dependency.entry(), "src/public.js");
    assert!(!dependency.uses_package_entry());
}

#[test]
fn a_manifest_accepts_a_git_dependency_pinned_to_a_tag() {
    let source = r#"{
        "id": "com.example.third-party-ui",
        "name": "Third-party UI",
        "entry": "main.js",
        "dependencies": {
            "omarchy-ui": {
                "git": "ssh://git@example.com/omarchy-ui.git",
                "tag": "v1.2.0",
                "entry": "src/public.js"
            }
        }
    }"#;

    let manifest = Manifest::parse(source).expect("a tag-pinned Git dependency should parse");
    let dependency = &manifest.dependencies()["omarchy-ui"];
    assert_eq!(dependency.branch(), None);
    assert_eq!(dependency.tag(), Some("v1.2.0"));
    assert_eq!(dependency.entry(), "src/public.js");
}

#[test]
fn a_git_dependency_cannot_select_a_branch_and_a_tag() {
    let source = r#"{
        "id": "com.example.third-party-ui",
        "name": "Third-party UI",
        "entry": "main.js",
        "dependencies": {
            "omarchy-ui": {
                "git": "https://github.com/example/omarchy-ui.git",
                "branch": "main",
                "tag": "v1.2.0"
            }
        }
    }"#;

    let error = Manifest::parse(source).expect_err("the ref is ambiguous");
    assert!(error.to_string().contains("either `branch` or `tag`"));
}

#[test]
fn a_git_dependency_entry_cannot_escape_its_checkout() {
    let source = r#"{
        "id": "com.example.third-party-ui",
        "name": "Third-party UI",
        "entry": "main.js",
        "dependencies": {
            "omarchy-ui": {
                "git": "https://github.com/example/omarchy-ui.git",
                "tag": "v1.2.0",
                "entry": "../private.js"
            }
        }
    }"#;

    let error = Manifest::parse(source).expect_err("the entry escapes the checkout");
    assert!(error.to_string().contains("path inside the Git repository"));
}

#[test]
fn a_git_dependency_cannot_use_a_runtime_module_name() {
    let source = r#"{
        "id": "com.example.shadow",
        "name": "Shadow",
        "entry": "main.js",
        "dependencies": {
            "gpui-kit": {
                "git": "https://github.com/example/not-gpui.git",
                "branch": "main"
            }
        }
    }"#;

    let error = Manifest::parse(source).expect_err("the dependency is unreachable");
    assert!(error.to_string().contains("reserved by gpui-shell"));
}

#[test]
fn a_git_dependency_rejects_refspec_syntax_in_a_branch() {
    let source = r#"{
        "id": "com.example.refspec",
        "name": "Refspec",
        "entry": "main.js",
        "dependencies": {
            "omarchy-ui": {
                "git": "https://github.com/example/omarchy-ui.git",
                "branch": "main:refs/heads/injected"
            }
        }
    }"#;

    let error = Manifest::parse(source).expect_err("a selector is not a refspec");
    assert!(error.to_string().contains("valid Git ref name"));
}
