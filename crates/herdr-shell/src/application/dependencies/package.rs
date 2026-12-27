use anyhow::{Context as _, Result, bail};
use std::path::{Path, PathBuf};

use crate::application::manifest::validate_entry;

const DEFAULT_ENTRY: &str = "index.js";

pub(super) fn resolve_entry(name: &str, entry: Option<&str>, root: &Path) -> Result<PathBuf> {
    let package_entry;
    let entry = match entry {
        Some(entry) => entry,
        None => {
            package_entry = package_main(name, root)?;
            &package_entry
        }
    };
    let path = root
        .join(entry)
        .canonicalize()
        .with_context(|| format!("Git dependency `{name}` has no entry `{entry}`"))?;
    if !path.starts_with(root) || !path.is_file() {
        bail!("Git dependency `{name}` entry `{entry}` is not a file inside its checkout");
    }
    Ok(path)
}

fn package_main(name: &str, root: &Path) -> Result<String> {
    let manifest = root.join("package.json");
    match manifest.symlink_metadata() {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(DEFAULT_ENTRY.into());
        }
        Err(error) => {
            return Err(error)
                .with_context(|| format!("inspecting package.json for Git dependency `{name}`"));
        }
    }
    let manifest = manifest
        .canonicalize()
        .with_context(|| format!("resolving package.json for Git dependency `{name}`"))?;
    if !manifest.starts_with(root) || !manifest.is_file() {
        bail!("Git dependency `{name}` package.json is not a file inside its checkout");
    }
    let source = std::fs::read_to_string(&manifest)
        .with_context(|| format!("reading package.json for Git dependency `{name}`"))?;
    let value: serde_json::Value = serde_json::from_str(&source).map_err(|error| {
        anyhow::anyhow!("Git dependency `{name}` package.json must contain valid JSON: {error}")
    })?;
    let object = value.as_object().ok_or_else(|| {
        anyhow::anyhow!("Git dependency `{name}` package.json must contain a JSON object")
    })?;
    let entry = match object.get("main") {
        None => return Ok(DEFAULT_ENTRY.into()),
        Some(serde_json::Value::String(entry)) => entry.clone(),
        Some(_) => {
            bail!("Git dependency `{name}` package.json `main` must be a string");
        }
    };
    if entry.contains('\\') || validate_entry(&entry).is_err() {
        bail!(
            "Git dependency `{name}` package.json `main` `{entry}` must be a path inside its checkout"
        );
    }
    Ok(entry)
}
