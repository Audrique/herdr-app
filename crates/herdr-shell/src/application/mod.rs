//! Application identity, resources, dependencies and reloads.
pub(crate) mod assets;
pub(crate) mod dependencies;
pub mod plugin;
pub(crate) mod storage;
pub(crate) mod watch;

use crate::{host::policy, runtime, set_storage_path};
use std::path::PathBuf;

/// Link the manifest's Git dependencies for an editor. Missing dependencies
/// may be fetched. Loading a script application also creates these links.
pub fn write_dependency_links(root: &std::path::Path) -> anyhow::Result<Vec<PathBuf>> {
    if !root.join(plugin::MANIFEST_FILE).is_file() {
        return Ok(Vec::new());
    }
    let manifest = plugin::PluginManifest::read(root)?;
    if manifest.dependencies().is_empty() {
        return Ok(Vec::new());
    }
    let store = dependencies::GitDependencyStore::for_user()?;
    let dependencies = store.materialize_all(&manifest)?;
    store.link_for_editor(root, &dependencies)
}

/// Use a stable application identity for storage and persisted panels across
/// upgrades and moves. IDs accept ASCII letters, digits, dots, underscores
/// and hyphens, excluding parent paths.
pub fn set_bundle_id(id: &str) -> anyhow::Result<PathBuf> {
    let directory = runtime::app_data_dir(id)?;
    set_storage_path(directory.join("store.json"));
    policy::update_default(|policy| policy.with_application(id));
    Ok(directory)
}
