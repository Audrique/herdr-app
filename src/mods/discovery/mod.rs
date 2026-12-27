//! Installed mods and one-shot checks use the same entry points and link declarations.
#[cfg(test)]
mod tests;

use crate::terminal::links;
use crate::workspace::{frame_dir, mods_dir};
use herdr_shell::manifest::MANIFEST_FILE;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
    time::SystemTime,
};

/// Where a mod would like to go the first time it appears (mod.json).
#[derive(Deserialize, Default, Clone)]
pub struct Hint {
    #[serde(default)]
    place: Option<String>,
    #[serde(default)]
    pub size: Option<f32>,
    /// `pane.go` can give it the keyboard.
    #[serde(default)]
    pub focusable: bool,
}

impl Hint {
    pub fn dock_edge(&self) -> Option<crate::layout::Edge> {
        use crate::layout::Edge;
        match self.place.as_deref() {
            Some("none") => None,
            Some("left") => Some(Edge::Left),
            Some("top") => Some(Edge::Top),
            Some("bottom") => Some(Edge::Bottom),
            _ => Some(Edge::Right),
        }
    }
}

#[derive(Clone)]
pub struct Found {
    pub dir: PathBuf,
    pub hint: Hint,
    pub has_view: bool,
    pub link_rules: Rc<[links::Rule]>,
    pub stamp: SystemTime,
    pub manifest_error: Option<String>,
}

pub fn scan(previous: &BTreeMap<String, Found>) -> BTreeMap<String, Found> {
    let mut found = scan_dir(&mods_dir(), "", previous);
    found.extend(scan_dir(&frame_dir(), "frame-", previous));
    found
}

fn scan_dir(
    root: &Path,
    prefix: &str,
    previous: &BTreeMap<String, Found>,
) -> BTreeMap<String, Found> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return BTreeMap::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            if name.starts_with('.') {
                return None;
            }
            let id = format!("{prefix}{name}");
            let found = inspect(entry.path(), previous.get(&id))?;
            Some((id, found))
        })
        .collect()
}

fn inspect(dir: PathBuf, previous: Option<&Found>) -> Option<Found> {
    let has_view = dir.join("main.js").is_file() || dir.join(MANIFEST_FILE).is_file();
    let has_link = dir.join("link.js").is_file();
    let path = dir.join("mod.json");
    if !has_view && !has_link && !path.is_file() {
        return None;
    }

    let previous_rules = previous
        .filter(|old| old.dir == dir)
        .map(|old| &old.link_rules);
    let link_manifest =
        (has_link && !has_view) || previous_rules.is_some_and(|rules| !rules.is_empty());
    let manifest = read_manifest(&path, link_manifest);
    let hint = manifest
        .as_ref()
        .ok()
        .and_then(|value| Hint::deserialize(value).ok())
        .unwrap_or_default();
    let (link_rules, manifest_error) = match manifest.and_then(link_rules) {
        Ok(rules) => {
            let error = (!rules.is_empty() && !has_link)
                .then(|| "mod.json declares link_handlers but link.js is missing".to_owned());
            (rules.into(), error)
        }
        // Keep working handlers during a partial editor write.
        Err(error) => (previous_rules.cloned().unwrap_or_default(), Some(error)),
    };
    if !has_view && !has_link && link_rules.is_empty() && manifest_error.is_none() {
        return None;
    }

    let stamp = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|file| file.metadata().ok()?.modified().ok())
        .max()
        .unwrap_or(SystemTime::UNIX_EPOCH);
    Some(Found {
        dir,
        hint,
        has_view,
        link_rules,
        stamp,
        manifest_error,
    })
}

fn read_manifest(path: &Path, link_manifest: bool) -> Result<Value, String> {
    let source = match std::fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) if link_manifest && error.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("mod.json: {error}"));
        }
        Err(_) => return Ok(Value::Null),
    };
    match serde_json::from_str::<Value>(&source) {
        Ok(value) if link_manifest && !value.is_object() => {
            Err("mod.json: expected a top-level object".into())
        }
        Ok(value) => Ok(value),
        Err(error) if link_manifest => Err(format!("mod.json: {error}")),
        Err(_) => Ok(Value::Null),
    }
}

fn link_rules(manifest: Value) -> Result<Vec<links::Rule>, String> {
    match manifest.get("link_handlers") {
        Some(rules) => {
            Vec::deserialize(rules).map_err(|error| format!("mod.json link_handlers: {error}"))
        }
        None => Ok(Vec::new()),
    }
}

pub(super) fn check_link_only(dir: &Path) -> anyhow::Result<bool> {
    let Some(found) = inspect(dir.to_owned(), None) else {
        return Ok(false);
    };
    if let Some(error) = found.manifest_error {
        anyhow::bail!(error);
    }
    if !found.has_view || !found.link_rules.is_empty() {
        herdr_shell::ShellRuntime::check_module(
            dir,
            "link.js",
            "handleLink",
            super::ModHost::Check.policy(),
        )?;
    }
    Ok(!found.has_view)
}
