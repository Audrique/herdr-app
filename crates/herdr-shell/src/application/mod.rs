//! Application identity, resources, dependencies and reloads.
pub(crate) mod assets;
pub(crate) mod dependencies;
pub mod manifest;
pub(crate) mod mount;
mod source;
pub use source::ApplicationSource;
pub(crate) mod storage;
pub(crate) mod watch;

use crate::{host::policy, runtime, set_storage_path};
use std::path::PathBuf;

/// Use a stable application identity for storage and persisted panels across
/// upgrades and moves. IDs accept ASCII letters, digits, dots, underscores
/// and hyphens, excluding parent paths.
pub fn set_bundle_id(id: &str) -> anyhow::Result<PathBuf> {
    let directory = runtime::app_data_dir(id)?;
    set_storage_path(directory.join("store.json"));
    policy::update_default(|policy| policy.with_application(id));
    Ok(directory)
}
