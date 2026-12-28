//! Bounded background polling for installs without filesystem notifications.
use anyhow::{Result, bail};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Paths relative to a mod root that the shell may write when opening a view.
/// Only the root gets a JS config. Declarations can also outlive a nested import.
pub fn is_editor_file(path: &Path) -> bool {
    path == Path::new("jsconfig.json")
        || path.file_name().is_some_and(|name| name == "gpui-kit.d.ts")
}

/// Whether a path relative to an application root is a relevant source/asset
/// change. Explicitly imported files are tracked separately, even when ignored.
pub fn application_file_counts(path: &Path) -> bool {
    if is_editor_file(path) {
        return false;
    }
    path.components().all(|component| {
        let name = component.as_os_str().to_string_lossy();
        !name.starts_with('.') && !name.ends_with('~') && name != "node_modules"
    })
}

// Editors may truncate and rewrite a file during one save.
const DEBOUNCE: Duration = Duration::from_millis(200);
const MAX_DEPTH: usize = 8;
const MAX_FILES: usize = 4096;
const SKIPPED_DIRECTORIES: [&str; 2] = ["node_modules", "target"];

/// Report a change once the source tree has been quiet for a full debounce interval.
pub(super) struct SourceWatcher {
    pub(super) directory: PathBuf,
    stamp: TreeStamp,
    changed_at: Option<Instant>,
}

impl SourceWatcher {
    /// Capture the baseline immediately so the first poll can detect a save.
    pub(super) fn new(directory: PathBuf) -> Result<Self> {
        let stamp = scan(&directory)?;
        Ok(Self {
            directory,
            stamp,
            changed_at: None,
        })
    }

    pub(super) fn poll(&mut self) -> Result<bool> {
        let stamp = scan(&self.directory)?;
        Ok(self.observe(stamp, Instant::now()))
    }

    fn observe(&mut self, stamp: TreeStamp, now: Instant) -> bool {
        if stamp != self.stamp {
            self.stamp = stamp;
            self.changed_at = Some(now);
        }
        if self
            .changed_at
            .is_some_and(|at| now.duration_since(at) >= DEBOUNCE)
        {
            self.changed_at = None;
            return true;
        }
        false
    }
}

// Poll metadata only. An edit preserving path, size and mtime is invisible.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct TreeStamp {
    files: usize,
    fingerprint: u64,
}

// During a checkout a missing directory temporarily counts as empty.
fn scan(directory: &Path) -> Result<TreeStamp> {
    scan_with_limit(directory, MAX_FILES)
}

fn scan_with_limit(directory: &Path, max_files: usize) -> Result<TreeStamp> {
    let mut stamp = TreeStamp::default();
    let mut pending = vec![(directory.to_path_buf(), 0usize)];

    while let Some((dir, depth)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }

            // DirEntry::file_type skips symlinks, including cycles.
            let Ok(file_type) = entry.file_type() else {
                continue;
            };

            if file_type.is_dir() {
                if depth < MAX_DEPTH && !SKIPPED_DIRECTORIES.contains(&name.as_ref()) {
                    pending.push((entry.path(), depth + 1));
                }
                continue;
            }

            if !file_type.is_file() || !name.ends_with(".js") && !name.ends_with(".mjs") {
                continue;
            }

            let Ok(metadata) = entry.metadata() else {
                continue;
            };

            if stamp.files >= max_files {
                bail!(
                    "source watch for `{}` exceeds the {max_files}-file limit",
                    directory.display()
                );
            }

            // The order of read_dir entries can change between scans.
            let mut file = DefaultHasher::new();
            (
                dir.as_path(),
                file_name,
                metadata.len(),
                metadata.modified().ok(),
            )
                .hash(&mut file);
            stamp.fingerprint = stamp.fingerprint.wrapping_add(file.finish());
            stamp.files += 1;
        }
    }

    Ok(stamp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::TempTree;

    #[test]
    fn report_once_per_settled_save_including_renames_and_removal() {
        let tree = TempTree::new("source-changes");
        tree.write("before.js", "export default 1");
        let mut watcher = SourceWatcher::new(tree.path().to_owned()).unwrap();
        assert!(!watcher.poll().unwrap());

        let mut now = Instant::now();
        let mut changed = |settled: bool| {
            let stamp = scan(tree.path()).unwrap();
            assert!(!watcher.observe(stamp, now));
            now += DEBOUNCE / 2;
            assert!(!watcher.observe(stamp, now));
            if settled {
                now += DEBOUNCE / 2;
                assert!(watcher.observe(stamp, now));
                assert!(!watcher.observe(stamp, now));
            }
        };
        std::fs::rename(tree.path().join("before.js"), tree.path().join("after.js")).unwrap();
        changed(true);
        tree.write("after.js", "");
        changed(false);
        tree.write("after.js", "export default 123");
        changed(false);
        tree.write("lib/helper.mjs", "export const x = 1;");
        changed(true);
        std::fs::remove_dir_all(tree.path()).unwrap();
        changed(true);
        assert_eq!(scan(tree.path()).unwrap(), TreeStamp::default());
    }

    #[test]
    fn scan_limits_apply_only_to_visible_sources() {
        let tree = TempTree::new("source-limit");
        assert_eq!(
            scan(&tree.path().join("missing")).unwrap(),
            TreeStamp::default()
        );
        for path in [
            "README.md",
            ".cache/ignored.js",
            "node_modules/lib/main.js",
            "target/dist.js",
            "lib/.secret.js",
            "backup.js~",
        ] {
            tree.write(path, "ignored");
        }
        assert_eq!(
            scan_with_limit(tree.path(), 0).unwrap(),
            TreeStamp::default()
        );
        tree.write("main.js", "x");
        assert_eq!(scan_with_limit(tree.path(), 1).unwrap().files, 1);
        tree.write("lib/more.mjs", "y");
        let error = scan_with_limit(tree.path(), 1).unwrap_err();
        assert!(
            error.to_string().contains("exceeds the 1-file limit"),
            "{error:#}"
        );
    }
}
