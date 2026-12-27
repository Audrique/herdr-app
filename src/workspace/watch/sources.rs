//! Remember only complete metadata scans. An unreadable tree invalidates the
//! previous comparison, even if the original files subsequently reappear.
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

type Stamp = BTreeMap<PathBuf, (u64, Option<SystemTime>)>;

#[derive(Default)]
pub struct ModSources(RefCell<HashMap<String, Stamp>>);

impl ModSources {
    pub fn remember(&self, name: &str, root: &Path) {
        let mut sources = self.0.borrow_mut();
        if !sources.contains_key(name)
            && let Some(stamp) = scan(root)
        {
            sources.insert(name.to_owned(), stamp);
        }
    }

    pub fn changed(&mut self, name: &str, root: &Path) -> bool {
        let sources = self.0.get_mut();
        let Some(stamp) = scan(root) else {
            sources.remove(name);
            return true;
        };
        if sources.get(name) == Some(&stamp) {
            return false;
        }
        sources.insert(name.to_owned(), stamp);
        true
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        self.0.get_mut().retain(|name, _| keep(name));
    }
}

fn scan(root: &Path) -> Option<Stamp> {
    let mut stamp = BTreeMap::new();
    let mut pending = vec![(root.to_path_buf(), 0)];
    let mut count = 0;
    while let Some((dir, depth)) = pending.pop() {
        for entry in std::fs::read_dir(dir).ok()? {
            let entry = entry.ok()?;
            count += 1;
            if count > 4096 {
                return None;
            }
            let path = entry.path();
            let Ok(relative) = path.strip_prefix(root) else {
                continue;
            };
            if !herdr_shell::application_file_counts(relative) {
                continue;
            }
            let meta = std::fs::metadata(&path).ok()?;
            if meta.is_dir() {
                if depth >= 8 {
                    return None;
                }
                pending.push((path, depth + 1));
            } else if meta.is_file() {
                stamp.insert(relative.to_path_buf(), (meta.len(), meta.modified().ok()));
            }
        }
    }
    Some(stamp)
}

/// The mod a changed path belongs to (`mods/<name>/...`).
pub fn mod_of(rel: &Path) -> Option<String> {
    let mut parts = rel.components();
    (parts.next()?.as_os_str() == "mods").then_some(())?;
    parts.next()?.as_os_str().to_str().map(str::to_owned)
}

#[test]
fn a_failed_scan_retires_the_last_successful_comparison() {
    let scratch = crate::test_home();
    let root = scratch.path().join("editor");
    let hidden = scratch.path().join("moved");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("main.js"), "export default 0").unwrap();
    let mut sources = ModSources::default();
    sources.remember("editor", &root);
    assert!(!sources.changed("editor", &root));
    std::fs::rename(&root, &hidden).unwrap();
    assert!(sources.changed("editor", &root));
    std::fs::rename(&hidden, &root).unwrap();
    assert!(sources.changed("editor", &root));
    assert!(!sources.changed("editor", &root));
}
