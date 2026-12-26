use std::path::Path;

use anyhow::Context as _;
use herdr_shell::{
    Capabilities,
    plugin::{MANIFEST_FILE, PluginManifest},
};

pub(super) fn grant(root: &Path) -> anyhow::Result<()> {
    let manifest = read_local_manifest(root)?;
    let store = herdr_shell::set_bundle_id(&herdr_shell::bundle_id_for_path(root))?;
    std::fs::create_dir_all(&store)
        .with_context(|| format!("cannot create mod storage in {}", store.display()))?;
    herdr_shell::set_capabilities(local_capabilities(root, &store, manifest.as_ref()));
    Ok(())
}

fn read_local_manifest(root: &Path) -> anyhow::Result<Option<PluginManifest>> {
    let path = root.join(MANIFEST_FILE);
    if !path.try_exists()? {
        return Ok(None);
    }
    PluginManifest::read(root)
        .map(Some)
        .with_context(|| format!("invalid {}", path.display()))
}

fn local_capabilities(
    root: &Path,
    store: &Path,
    manifest: Option<&PluginManifest>,
) -> Capabilities {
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

        let manifest = read_local_manifest(root)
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

        let error = read_local_manifest(root).expect_err("future shells are incompatible");
        assert!(
            format!("{error:#}").contains("requires gpui-shell 99.0.0"),
            "{error:#}"
        );
    }
}
