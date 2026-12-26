use std::path::Path;

use super::super::parse_link_rules;

/// Returns true when the mod consists entirely of link handlers.
pub(super) fn check_link_only(dir: &Path) -> anyhow::Result<bool> {
    let has_link = dir.join("link.js").is_file();
    let standalone = has_link && !dir.join("main.js").is_file();
    let source = std::fs::read_to_string(dir.join("mod.json"));
    let rules = parse_link_rules(&source, standalone).map_err(anyhow::Error::msg)?;
    anyhow::ensure!(
        rules.is_empty() || has_link,
        "mod.json declares link_handlers but link.js is missing"
    );
    if standalone || !rules.is_empty() {
        herdr_shell::ShellRuntime::check_module(dir, "link.js", "handleLink")?;
    }
    Ok(standalone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::scan_dir;
    use std::{collections::BTreeMap, rc::Rc};

    #[test]
    fn link_check_requires_the_named_export_without_running_the_module() {
        let scratch = crate::test_home();
        let dir = scratch.path();
        let entry = dir.join("link.js");
        std::fs::write(&entry, "export default function handleLink() {}").unwrap();
        let error = check_link_only(dir).unwrap_err().to_string();
        assert!(error.contains("handleLink"), "{error}");

        std::fs::write(
            dir.join("implementation.js"),
            r#"
            throw new Error("dependency ran");
            export function open() { throw new Error("handler ran"); }
        "#,
        )
        .unwrap();
        std::fs::write(
            &entry,
            r#"
            throw new Error("module ran");
            export { open as handleLink } from "./implementation.js";
        "#,
        )
        .unwrap();
        assert!(check_link_only(dir).unwrap());
    }

    #[test]
    fn scan_and_check_reject_a_broken_manifest_when_the_mod_handles_links() {
        let scratch = crate::test_home();
        let root = scratch.path();
        let dir = root.join("example");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.js"), "export default class {}").unwrap();
        std::fs::write(dir.join("mod.json"), r#"{"place":"none",}"#).unwrap();

        let views = scan_dir(root, "", &BTreeMap::new());
        assert!(
            !check_link_only(&dir).unwrap(),
            "a plain view still runs the normal view check"
        );
        assert!(views["example"].manifest_error.is_none());

        std::fs::write(dir.join("link.js"), "export function helper() {}").unwrap();
        assert!(
            !check_link_only(&dir).unwrap(),
            "a view with an ordinary helper still uses the view check"
        );
        let helpers = scan_dir(root, "", &views);
        assert!(helpers["example"].manifest_error.is_none());

        let manifest = dir.join("mod.json");
        std::fs::write(
            &manifest,
            r#"{"link_handlers":[{"kind":"url","pattern":"^http://localhost:"}]}"#,
        )
        .unwrap();
        assert!(
            check_link_only(&dir)
                .unwrap_err()
                .to_string()
                .contains("handleLink")
        );

        std::fs::remove_file(dir.join("main.js")).unwrap();
        std::fs::write(&manifest, r#"{"place":"none",}"#).unwrap();
        let error = check_link_only(&dir).unwrap_err().to_string();
        assert!(error.starts_with("mod.json:"), "{error}");
        let links = scan_dir(root, "", &views);
        assert_eq!(
            links["example"].manifest_error.as_deref(),
            Some(error.as_str())
        );
    }

    #[test]
    fn a_nonobject_link_manifest_is_rejected_and_keeps_working_rules() {
        let scratch = crate::test_home();
        let root = scratch.path();
        let dir = root.join("example");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("link.js"), "export function handleLink() {}").unwrap();
        let manifest = dir.join("mod.json");
        std::fs::write(
            &manifest,
            r#"{"link_handlers":[{"kind":"url","pattern":"^http://localhost:"}]}"#,
        )
        .unwrap();
        let original = scan_dir(root, "", &BTreeMap::new());
        assert_eq!(original["example"].link_rules.len(), 1);

        for invalid in ["[]", "null", "\"rules\"", "7", "false"] {
            std::fs::write(&manifest, invalid).unwrap();
            let error = "mod.json: expected a top-level object";
            assert_eq!(check_link_only(&dir).unwrap_err().to_string(), error);
            let found = scan_dir(root, "", &original);
            assert_eq!(found["example"].manifest_error.as_deref(), Some(error));
            assert!(Rc::ptr_eq(
                &found["example"].link_rules,
                &original["example"].link_rules
            ));
        }

        std::fs::write(&manifest, "{}").unwrap();
        assert!(check_link_only(&dir).unwrap());
        let found = scan_dir(root, "", &original);
        assert!(found["example"].link_rules.is_empty());
        assert!(found["example"].manifest_error.is_none());
    }
}
