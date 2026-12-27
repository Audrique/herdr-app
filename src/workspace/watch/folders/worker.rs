use super::{Worker, add_pending};
use notify::{RecursiveMode, Watcher as _};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

const BATCH: Duration = Duration::from_millis(150);

#[cfg(target_os = "linux")]
use super::linux::watch_directories;

#[cfg(not(target_os = "linux"))]
fn watch_directories(root: &Path) -> Result<HashSet<PathBuf>, String> {
    Ok(HashSet::from([root.to_owned()]))
}

fn folder_watch_mode() -> RecursiveMode {
    // Inotify consumes a watch per directory; FSEvents and Windows recurse natively.
    if cfg!(target_os = "linux") {
        RecursiveMode::NonRecursive
    } else {
        RecursiveMode::Recursive
    }
}

#[derive(Default)]
struct Changes {
    paths: HashSet<PathBuf>,
    removed: HashSet<PathBuf>,
    refresh: bool,
}

impl Changes {
    fn rescan(&mut self, root: &Path, directories: &HashSet<PathBuf>) {
        self.paths.clear();
        self.paths.insert(root.to_owned());
        self.removed.clone_from(directories);
        self.refresh = true;
    }

    fn collect(
        &mut self,
        root: &Path,
        directories: &HashSet<PathBuf>,
        event: notify::Result<notify::Event>,
    ) {
        let Ok(event) = event else {
            return self.rescan(root, directories);
        };
        if event.need_rescan() {
            return self.rescan(root, directories);
        }
        if matches!(
            event.kind,
            notify::EventKind::Remove(_)
                | notify::EventKind::Modify(notify::event::ModifyKind::Name(_))
        ) {
            self.removed.extend(
                event
                    .paths
                    .iter()
                    .filter(|p| directories.contains(*p))
                    .cloned(),
            );
        }
        self.refresh |= event.paths.iter().any(|p| {
            p.file_name()
                .is_some_and(|n| n == ".gitignore" || n == "exclude")
                || (matches!(event.kind, notify::EventKind::Create(_)) && p.is_dir())
                || (matches!(event.kind, notify::EventKind::Remove(_)) && directories.contains(p))
        }) || matches!(
            event.kind,
            notify::EventKind::Modify(notify::event::ModifyKind::Name(_))
        );
        add_pending(&mut self.paths, root, event.paths);
    }

    fn refresh_watches(
        &self,
        root: &Path,
        watched: &mut HashSet<PathBuf>,
        watcher: &mut notify::RecommendedWatcher,
    ) -> Result<(), String> {
        if !cfg!(target_os = "linux") || !self.refresh {
            return Ok(());
        }
        let next = watch_directories(root)?;
        // An inode can be replaced at the same path within one batch. Its
        // descendants also lost their inotify watches.
        let replaced = |path: &PathBuf| path.ancestors().any(|p| self.removed.contains(p));
        for path in watched.iter() {
            if !next.contains(path) || replaced(path) {
                let _ = watcher.unwatch(path);
            }
        }
        for path in &next {
            if !watched.contains(path) || replaced(path) {
                watch(watcher, path)?;
            }
        }
        *watched = next;
        Ok(())
    }
}

fn watch(watcher: &mut notify::RecommendedWatcher, path: &Path) -> Result<(), String> {
    watcher
        .watch(path, folder_watch_mode())
        .map_err(|e| format!("cannot watch {}: {e}", path.display()))
}

impl Worker {
    pub(super) fn start(self) -> Result<(), String> {
        let mut directories = watch_directories(&self.root)?;
        let (tx, events) = mpsc::sync_channel(1024);
        let overflow = Arc::new(AtomicBool::new(false));
        let lost = overflow.clone();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if event.as_ref().is_ok_and(|e| {
                    !e.need_rescan() && matches!(e.kind, notify::EventKind::Access(_))
                }) {
                    return;
                }
                if tx.try_send(event).is_err() {
                    lost.store(true, Ordering::Relaxed);
                }
            })
            .map_err(|e| format!("cannot watch: {e}"))?;
        for path in &directories {
            watch(&mut watcher, path)?;
        }
        std::thread::Builder::new()
            .name("folder-watch".into())
            .spawn(move || {
                while self.owner.strong_count() > 0 {
                    let deadline = Instant::now() + BATCH;
                    let mut changes = Changes::default();
                    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                        match events.recv_timeout(left) {
                            Ok(event) => changes.collect(&self.root, &directories, event),
                            Err(mpsc::RecvTimeoutError::Disconnected) => return,
                            Err(mpsc::RecvTimeoutError::Timeout) => break,
                        }
                    }
                    if self.owner.strong_count() == 0 {
                        break;
                    }
                    if overflow.swap(false, Ordering::Relaxed) {
                        changes.rescan(&self.root, &directories);
                    }
                    // Re-register off the notify callback thread and before delivery.
                    if let Err(e) =
                        changes.refresh_watches(&self.root, &mut directories, &mut watcher)
                    {
                        tracing::warn!("{e}");
                        break;
                    }
                    if !changes.paths.is_empty() && !self.deliver(changes.paths) {
                        break;
                    }
                }
            })
            .map_err(|e| format!("cannot start folder watcher: {e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn native_recursive_backends_register_only_the_root() {
        let (_scratch, root) = super::super::tests::test_repo();
        std::fs::create_dir_all(root.join("target/deep")).unwrap();
        std::fs::write(root.join(".gitignore"), "target/\n").unwrap();
        assert_eq!(folder_watch_mode(), RecursiveMode::Recursive);
        assert_eq!(
            watch_directories(&root).unwrap(),
            HashSet::from([root.clone()])
        );
    }

    #[test]
    fn a_rescan_discards_partial_paths_and_replaces_all_watches() {
        let root = Path::new("/project");
        let directories = HashSet::from([
            root.to_owned(),
            root.join("sub"),
            PathBuf::from("/external/git"),
        ]);
        for event in [
            Ok(notify::Event::new(notify::EventKind::Other)
                .set_flag(notify::event::Flag::Rescan)
                .add_path(root.join("partial"))),
            Err(notify::Error::generic("lost events")),
        ] {
            let mut changes = Changes::default();
            changes.paths.insert(root.join("stale"));
            changes.collect(root, &directories, event);
            assert!(changes.refresh);
            assert_eq!(changes.paths, HashSet::from([root.to_owned()]));
            assert_eq!(changes.removed, directories);
        }
    }
}
