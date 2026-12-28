//! File ownership during install, upgrade, cloning and layout recovery.
use super::{
    DECLARATIONS, DEFAULT_ADDONS, DEFAULT_MODS, FRAME_MODS, MAIN, MAIN_JSON, app_dir, frame_dir,
    main_layout, mod_store_path, mods_dir,
};
use crate::layout::Node;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[cfg(test)]
mod tests;

const AGENTS_MD: &str = include_str!("../../../defaults/AGENTS.md");

/// Writes the agent guide and API types, and installs or updates the default
/// mods. Shipped mods are replaced whole; edits are first moved to a clone.
pub fn install() -> std::io::Result<Vec<String>> {
    let dir = app_dir();
    import_shipped_stores(&dir);
    std::fs::create_dir_all(mods_dir())?;
    write_if_changed(&dir.join("AGENTS.md"), AGENTS_MD)?;
    // Agents read AGENTS.md now; the pointer file we used to write goes (only ours).
    if std::fs::read_to_string(dir.join("CLAUDE.md")).is_ok_and(|s| s == "@AGENTS.md\n") {
        let _ = std::fs::remove_file(dir.join("CLAUDE.md"));
    }
    write_if_changed(&dir.join("herdr.d.ts"), DECLARATIONS)?;
    let types = herdr_shell::type_declarations(&herdr_shell::Policy::new());
    write_if_changed(&dir.join("gpui-kit.d.ts"), &types)?;
    let _ = std::fs::remove_dir_all(frame_dir());
    write_mod_files(&frame_dir(), FRAME_MODS, "")?;
    let recovered = Bundle::Default.sync(&mods_dir(), &dir.join("installed.json"), DEFAULT_MODS)?;
    Bundle::Addon.sync(
        &mods_dir(),
        &dir.join("installed-addons.json"),
        DEFAULT_ADDONS,
    )?;
    Ok(recovered)
}

// The store is keyed by the complete props. Use the same block as the live view
// so a layout change cannot silently seed an unused file.
fn import_shipped_stores(dir: &Path) {
    let layout = main_layout();
    for (id, keys) in [
        (
            "spaces",
            &[
                ("machines.reconnecting", "machines.reconnecting"),
                ("machines.folded", "machines.folded"),
            ][..],
        ),
        ("tabs", &[("panels", "panels")][..]),
        (
            "agents",
            &[
                ("pins", "agents.pendingPins"),
                ("changed", "agents.changed"),
            ][..],
        ),
    ] {
        let Some(crate::layout::Content::Mod { name, props }) =
            layout.find(id).and_then(Node::content)
        else {
            tracing::warn!("missing layout mod {id}");
            continue;
        };
        let destination = mod_store_path(dir, name, props);
        if let Err(error) = import_shipped_store(dir, id, &destination, keys) {
            tracing::warn!("cannot import the old {id} store: {error}");
        }
    }
}

fn import_shipped_store(
    home: &Path,
    legacy: &str,
    path: &Path,
    keys: &[(&str, &str)],
) -> std::io::Result<()> {
    if present(path)? {
        return Ok(());
    }
    let source = home.join("data").join(legacy).join("store.json");
    let Some(mut old) = herdr_storage::store::load(&source).map_err(std::io::Error::other)? else {
        return Ok(());
    };
    let values: serde_json::Map<String, Value> = keys
        .iter()
        .filter_map(|&(from, to)| {
            old.remove(from)
                .filter(Value::is_string)
                .map(|value| (to.into(), value))
        })
        .collect();
    let bytes = herdr_storage::store::encode(&values).map_err(std::io::Error::other)?;
    herdr_storage::store::persist(path, &bytes).map_err(std::io::Error::other)
}

fn present(path: &Path) -> std::io::Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn available_name(
    base: &str,
    taken: impl Fn(&str) -> std::io::Result<bool>,
) -> std::io::Result<String> {
    let mut name = base.to_owned();
    let mut index = 2;
    while taken(&name)? {
        name = format!("{base}-{index}");
        index += 1;
    }
    Ok(name)
}

pub(crate) fn write_mod_files(
    root: &Path,
    files: &[(&str, &[u8])],
    prefix: &str,
) -> std::io::Result<()> {
    for (path, bytes) in files.iter().filter(|(p, _)| p.starts_with(prefix)) {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap())?;
        std::fs::write(&file, bytes)?;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bundle {
    Default,
    Addon,
}

// Only paths observed on disk and matched to shipped contents can be removed.
// A matching tree can still contain editor settings or acquire a new file.
#[derive(Default)]
struct ShippedCopy {
    files: Vec<PathBuf>,
    directories: Vec<PathBuf>,
}

impl ShippedCopy {
    fn remove(self) -> std::io::Result<()> {
        for file in self.files {
            std::fs::remove_file(file)?;
        }
        for directory in self.directories {
            if let Err(error) = std::fs::remove_dir(directory)
                && error.kind() != std::io::ErrorKind::DirectoryNotEmpty
            {
                return Err(error);
            }
        }
        Ok(())
    }
}

impl Bundle {
    fn sync(
        self,
        mods: &Path,
        record: &Path,
        sources: &[(&str, &[u8])],
    ) -> std::io::Result<Vec<String>> {
        let mut recovered = Vec::new();
        let mut installed = read_installed(record);
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for (path, bytes) in sources {
            let (name, file) = path
                .split_once('/')
                .expect("bundled files have a mod directory");
            groups.entry(name).or_default().push((file, *bytes));
        }

        for (name, previous) in &installed {
            if !name.starts_with("layout:")
                && !groups.contains_key(name.as_str())
                && direct_child(name)
                && let Some(copy) = self.verified_copy(&mods.join(name), previous)
            {
                copy.remove()?;
            }
        }
        installed
            .retain(|name, _| name.starts_with("layout:") || groups.contains_key(name.as_str()));

        for (name, files) in groups {
            let target = mods.join(name);
            let shipped: Files = files
                .iter()
                .map(|(file, bytes)| (file.to_string(), fingerprint(bytes)))
                .collect();
            if present(&target)? {
                let previous = installed.get(name);
                // A local addon is opt-in. Only update copies we installed and still recognize.
                if self == Self::Addon && previous.is_none() {
                    continue;
                }
                let expected = previous.unwrap_or(&shipped);
                if let Some(copy) = self.verified_copy(&target, expected) {
                    if *expected == shipped {
                        installed.insert(name.to_owned(), shipped);
                        continue;
                    }
                    copy.remove()?;
                } else if self == Self::Addon {
                    continue;
                } else {
                    let clone = available_name(&format!("{name}-edited"), |candidate| {
                        present(&mods.join(candidate))
                    })?;
                    std::fs::rename(&target, mods.join(&clone))?;
                    recovered.push(clone);
                }
            }
            write_mod_files(&target, &files, "")?;
            installed.insert(name.to_owned(), shipped);
        }
        write_installed(record, &installed)?;
        Ok(recovered)
    }

    fn verified_copy(self, dir: &Path, files: &Files) -> Option<ShippedCopy> {
        if !dir.symlink_metadata().ok()?.is_dir() {
            return None;
        }
        let mut copy = ShippedCopy::default();
        self.collect_files(dir, "", files, &mut copy)?;
        (copy.files.len() == files.len()).then_some(copy)
    }

    /// Missing, unreadable, linked or unrecognized content belongs to the user.
    fn collect_files(
        self,
        dir: &Path,
        prefix: &str,
        files: &Files,
        copy: &mut ShippedCopy,
    ) -> Option<()> {
        let mut recognized = false;
        for entry in std::fs::read_dir(dir).ok()? {
            let entry = entry.ok()?;
            let kind = entry.file_type().ok()?;
            let name = entry.file_name().into_string().ok()?;
            let key = format!("{prefix}{name}");
            let path = entry.path();
            if kind.is_symlink() {
                return None;
            }
            if self == Self::Default && matches!(name.as_str(), ".DS_Store" | ".vscode") {
                continue;
            }
            if kind.is_dir() {
                self.collect_files(&path, &format!("{key}/"), files, copy)?;
            } else if kind.is_file() {
                match files.get(&key) {
                    Some(hash) if *hash == fingerprint(&std::fs::read(&path).ok()?) => {
                        copy.files.push(path)
                    }
                    // Leave editor files in place, even after the last shipped
                    // import in this directory moves to another module.
                    None if herdr_shell::is_editor_file(Path::new(&key)) => {}
                    _ => return None,
                }
            } else {
                return None;
            }
            recognized = true;
        }
        // An empty directory can be a personal addition.
        if !recognized && !prefix.is_empty() {
            return None;
        }
        copy.directories.push(dir.to_owned());
        Some(())
    }
}

fn direct_child(name: &str) -> bool {
    Path::new(name).file_name() == Some(name.as_ref())
}

fn read_installed(path: &Path) -> Installed {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write_installed(path: &Path, installed: &Installed) -> std::io::Result<()> {
    write_if_changed(path, serde_json::to_string_pretty(installed)? + "\n")
}

pub fn install_layouts() -> std::io::Result<Vec<String>> {
    sync_layouts(&app_dir(), &[(MAIN, MAIN_JSON)])
}

fn sync_layouts(home: &Path, layouts: &[(&str, &str)]) -> std::io::Result<Vec<String>> {
    let mut recovered = Vec::new();
    let record = home.join("installed.json");
    let mut installed = read_installed(&record);
    let dir = home.join("layouts");
    std::fs::create_dir_all(&dir)?;
    if dir.join(".base").exists() {
        std::fs::remove_dir_all(dir.join(".base"))?;
    }
    let dropped: Vec<String> = installed
        .keys()
        .filter(|k| {
            k.strip_prefix("layout:")
                .is_some_and(|n| !layouts.iter().any(|(name, _)| *name == n))
        })
        .cloned()
        .collect();
    for key in dropped {
        let name = &key["layout:".len()..];
        let path = dir.join(format!("{name}.json"));
        if direct_child(name)
            && path.symlink_metadata().is_ok_and(|m| m.is_file())
            && std::fs::read_to_string(&path)
                .is_ok_and(|text| layout_fingerprint(&text).matches(&installed[&key]))
        {
            std::fs::remove_file(path)?;
            let _ = std::fs::remove_file(dir.join(".state").join(format!("{name}.json")));
        }
        installed.remove(&key);
    }
    for (name, text) in layouts {
        let key = format!("layout:{name}");
        let hash = layout_fingerprint(text);
        let path = dir.join(format!("{name}.json"));
        if path.exists() {
            let current = layout_fingerprint(&std::fs::read_to_string(&path)?);
            if current != hash {
                match installed
                    .get(&key)
                    .filter(|entry| entry.contains_key("json"))
                {
                    None => {
                        // Without an installed fingerprint there is no way to tell
                        // if the layout was edited. Keep it aside quietly.
                        herdr_storage::move_to_backup(
                            &path,
                            &format!("before-{}", env!("CARGO_PKG_VERSION")),
                        )?;
                    }
                    Some(was) if !current.matches(was) => {
                        let reserved = crate::workspace::settings::saved_layout_names(home);
                        let clone = available_name(&format!("{name}-edited"), |candidate| {
                            let file = format!("{candidate}.json");
                            Ok(reserved
                                .as_ref()
                                .is_some_and(|names| names.contains(candidate))
                                || present(&dir.join(&file))?
                                || present(&dir.join(".state").join(&file))?)
                        })?;
                        copy_layout_state(home, name, &clone)?;
                        std::fs::rename(&path, dir.join(format!("{clone}.json")))?;
                        if let Err(error) =
                            crate::workspace::settings::copy_layout_options(home, name, &clone)
                        {
                            tracing::warn!(
                                "cannot copy layout options from {name} to {clone}: {error}"
                            );
                        }
                        recovered.push(clone);
                    }
                    Some(_) => {}
                }
            }
        }
        write_if_changed(&path, text)?;
        installed.insert(
            key,
            [
                ("json".into(), hash.sorted),
                ("json_ordered".into(), hash.ordered),
            ]
            .into(),
        );
    }
    write_installed(&record, &installed)?;
    Ok(recovered)
}

#[derive(PartialEq, Eq)]
struct LayoutFingerprint {
    sorted: String,
    ordered: String,
}

impl LayoutFingerprint {
    fn matches(&self, installed: &Files) -> bool {
        // 0.1.18 used the sorted hash and preview builds used the ordered
        // hash. Once both are recorded, reordering options counts as an edit.
        if let Some(ordered) = installed.get("json_ordered") {
            ordered == &self.ordered
        } else {
            installed
                .get("json")
                .is_some_and(|hash| hash == &self.sorted || hash == &self.ordered)
        }
    }
}

fn layout_fingerprint(text: &str) -> LayoutFingerprint {
    let Ok(mut value) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
        let sorted = fingerprint(text.as_bytes());
        return LayoutFingerprint {
            ordered: sorted.clone(),
            sorted,
        };
    };
    crate::layout_sync::normalize(&mut value);
    let options = value.get("options").and_then(Value::as_object).cloned();
    value.sort_all_objects();
    let sorted = fingerprint(value.to_string().as_bytes());
    let ordered = if let Some(options) = options {
        value["options"] = Value::Object(
            options
                .into_iter()
                .map(|(key, mut option)| {
                    option.sort_all_objects();
                    (key, option)
                })
                .collect(),
        );
        fingerprint(value.to_string().as_bytes())
    } else {
        sorted.clone()
    };
    LayoutFingerprint { sorted, ordered }
}

fn copy_layout_state(home: &Path, name: &str, to: &str) -> std::io::Result<()> {
    let dir = home.join("layouts/.state");
    let source = dir.join(format!("{name}.json"));
    if source.try_exists()? {
        std::fs::copy(source, dir.join(format!("{to}.json")))?;
    }
    Ok(())
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn clone_mod(name: &str, to: &str) -> std::io::Result<()> {
    clone_mod_at(&mods_dir(), name, to)
}

fn clone_mod_at(mods: &Path, name: &str, to: &str) -> std::io::Result<()> {
    if !valid_name(name) || !valid_name(to) {
        return Err(std::io::Error::other("names use letters, digits, - or _"));
    }
    let source = mods.join(name);
    let target = mods.join(to);
    if !source.is_dir() {
        return Err(std::io::Error::other("no such mod"));
    }
    std::fs::create_dir(&target)?;
    fn copy(source: &Path, target: &Path, from: &str, to: &str) -> std::io::Result<()> {
        for entry in std::fs::read_dir(source)? {
            let entry = entry?;
            let dest = target.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                std::fs::create_dir(&dest)?;
                copy(&entry.path(), &dest, from, to)?;
            } else {
                let bytes = std::fs::read(entry.path())?;
                std::fs::copy(entry.path(), &dest)?;
                if let Ok(text) = std::str::from_utf8(&bytes) {
                    let mut text = text
                        .replace(&format!("mods/{from}/"), &format!("mods/{to}/"))
                        .replace(&format!("\"mods/{from}\""), &format!("\"mods/{to}\""))
                        .replace(&format!("'mods/{from}'"), &format!("'mods/{to}'"));
                    for key in ["mod", "\"mod\"", "'mod'"] {
                        for space in ["", " "] {
                            for quote in ["\"", "'"] {
                                text = text.replace(
                                    &format!("{key}:{space}{quote}{from}{quote}"),
                                    &format!("{key}:{space}{quote}{to}{quote}"),
                                );
                            }
                        }
                    }
                    std::fs::write(dest, text)?;
                }
            }
        }
        Ok(())
    }
    let result = (|| {
        copy(&source, &target, name, to)?;
        let path = target.join("mod.json");
        let mut meta: Value = if path.exists() {
            serde_json::from_str(&std::fs::read_to_string(&path)?)?
        } else {
            json!({})
        };
        let Some(object) = meta.as_object_mut() else {
            return Err(std::io::Error::other("mod.json must be an object"));
        };
        object.insert(
            "cloned_from".into(),
            json!({ "name": name, "version": env!("CARGO_PKG_VERSION") }),
        );
        std::fs::write(path, serde_json::to_string_pretty(&meta)?)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(target);
    }
    result
}

/// File path (inside the mod) to content fingerprint.
type Files = std::collections::BTreeMap<String, String>;
/// Default mods Herdr installed, with the files as installed.
type Installed = std::collections::BTreeMap<String, Files>;

/// FNV-1a: stable across builds, unlike std's hasher.
fn fingerprint(bytes: &[u8]) -> String {
    let h = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ *b as u64).wrapping_mul(0x100000001b3)
    });
    format!("{h:016x}")
}

fn write_if_changed(path: &Path, content: impl AsRef<[u8]>) -> std::io::Result<()> {
    let content = content.as_ref();
    if std::fs::read(path).ok().as_deref() != Some(content) {
        herdr_storage::write_atomic(path, content)?;
    }
    Ok(())
}
