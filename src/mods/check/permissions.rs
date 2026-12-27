use std::path::Path;

use anyhow::Context as _;
use herdr_shell::{ApplicationSource, Capabilities, Policy, manifest::Manifest};

pub(super) fn grant(source: &ApplicationSource, host: Policy) -> anyhow::Result<Policy> {
    let root = source.root();
    let id = herdr_shell::bundle_id_for_path(root);
    let store = herdr_shell::app_data_dir(&id)?;
    std::fs::create_dir_all(&store)
        .with_context(|| format!("cannot create mod storage in {}", store.display()))?;
    Ok(host
        .with_application(id)
        .with_storage_path(store.join("store.json"))
        .with_capabilities(local_capabilities(root, &store, source.manifest())))
}

fn local_capabilities(root: &Path, store: &Path, manifest: Option<&Manifest>) -> Capabilities {
    manifest
        .map_or_else(
            || Capabilities::new().storage(true),
            |manifest| manifest.capabilities(root, store),
        )
        .read_roots([root.to_owned(), store.to_owned()])
        .write_roots([store.to_owned()])
        .exit(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_local_application_manifest_grants_its_declared_network_capabilities() {
        let temp = crate::test_home();
        let root = temp.path();
        let data = root.join("data");
        std::fs::write(
            root.join("gpui-shell.json"),
            r#"{
              "id": "com.example.market",
              "name": "Market",
              "version": "1.0.0",
              "entry": "main.js",
              "capabilities": {
                "network": { "hosts": ["quotes.example.com"] },
                "storage": true,
                "clipboard": { "write": true }
              }
            }"#,
        )
        .expect("manifest");

        let manifest = Manifest::read_optional(root)
            .expect("valid manifest")
            .expect("present manifest");
        let capabilities = local_capabilities(root, &data, Some(&manifest));
        assert!(capabilities.may_reach("quotes.example.com"));
        assert!(capabilities.has_storage());
        assert!(capabilities.is_clipboard_writable());
        assert!(!capabilities.is_clipboard_readable());
        assert!(!capabilities.may_reach("trade.example.com"));
    }

    #[test]
    fn an_incompatible_local_manifest_is_refused_before_loading_script() {
        let temp = crate::test_home();
        let root = temp.path();
        std::fs::write(
            root.join("gpui-shell.json"),
            r#"{
              "id": "com.example.future",
              "name": "Future",
              "version": "1.0.0",
              "shell-version": "99.0.0",
              "entry": "main.js"
            }"#,
        )
        .expect("manifest");

        let error = Manifest::read_optional(root).expect_err("future shells are incompatible");
        assert!(
            format!("{error:#}").contains("requires gpui-shell 99.0.0"),
            "{error:#}"
        );
    }
}
