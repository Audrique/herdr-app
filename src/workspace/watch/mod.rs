//! Own the home watcher for one window. Publish source revisions immediately
//! and coalesce repeated paths until the window drains the next batch.
mod folders;
mod sources;
#[cfg(test)]
mod tests;

pub use folders::next_change;
use notify::{RecursiveMode, Watcher as _};
pub use sources::{ModSources, mod_of};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub struct FileEvents {
    pub changes: async_channel::Receiver<()>,
    root: PathBuf,
    revisions: Arc<Mutex<Revisions>>,
    _watcher: Option<notify::RecommendedWatcher>,
}

#[derive(Default)]
struct Revisions {
    next: u64,
    all: u64,
    roots: BTreeMap<PathBuf, u64>,
    pending: BTreeSet<PathBuf>,
}

impl Revisions {
    fn changed(&mut self, changed: Vec<PathBuf>, rescan: bool) -> bool {
        if rescan {
            self.next += 1;
            self.all = self.next;
            self.roots.clear();
        }
        let wake = self.pending.is_empty() && !changed.is_empty();
        for path in changed {
            if let Some(name) = mod_of(&path) {
                self.next += 1;
                self.roots
                    .insert(PathBuf::from("mods").join(name), self.next);
            }
            self.pending.insert(path);
        }
        wake
    }
}

impl FileEvents {
    #[cfg(test)]
    pub fn for_test(root: PathBuf) -> Self {
        let (_, changes) = async_channel::bounded(1);
        Self {
            changes,
            root,
            revisions: Default::default(),
            _watcher: None,
        }
    }

    pub fn take_changes(&self) -> Vec<PathBuf> {
        let mut revisions = self
            .revisions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        std::mem::take(&mut revisions.pending).into_iter().collect()
    }

    pub fn revision_provider(&self) -> impl Fn(&Path) -> Option<u64> + 'static {
        let base = self.root.clone();
        let revisions = self.revisions.clone();
        move |root| {
            let relative = root.strip_prefix(&base).ok()?;
            if relative.components().count() != 2 || !relative.starts_with("mods") {
                return None;
            }
            let revisions = revisions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            Some(
                revisions
                    .roots
                    .get(relative)
                    .copied()
                    .unwrap_or(revisions.all),
            )
        }
    }

    pub fn start(home: &Path, #[cfg(test)] executor: gpui::BackgroundExecutor) -> Option<Self> {
        let (tx, rx) = async_channel::bounded(1);
        #[cfg(test)]
        let tx = test_notifications(tx, executor);
        let root = home.canonicalize().unwrap_or_else(|_| home.to_path_buf());
        let base = root.clone();
        let revisions = Arc::new(Mutex::new(Revisions::default()));
        let event_revisions = revisions.clone();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                let (changed, rescan) = changes(&base, event);
                let wake = event_revisions
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .changed(changed, rescan);
                if wake {
                    #[cfg(not(test))]
                    let _ = tx.try_send(());
                    #[cfg(test)]
                    let _ = tx.send(());
                }
            })
            .map_err(|e| tracing::warn!("file watching unavailable ({e}); polling instead"))
            .ok()?;
        watcher
            .watch(&root, RecursiveMode::Recursive)
            .map_err(|e| tracing::warn!("cannot watch {} ({e}); polling instead", root.display()))
            .ok()?;
        Some(Self {
            changes: rx,
            root,
            revisions,
            _watcher: Some(watcher),
        })
    }
}

// Stop the receiving task immediately even when the OS backend shuts down asynchronously.
impl Drop for FileEvents {
    fn drop(&mut self) {
        self.changes.close();
    }
}

fn changes(base: &Path, event: notify::Result<notify::Event>) -> (Vec<PathBuf>, bool) {
    let Ok(event) = event else {
        return (Vec::new(), true);
    };
    if !event.need_rescan() && matches!(event.kind, notify::EventKind::Access(_)) {
        return (Vec::new(), false);
    }
    let rescan = event.need_rescan()
        || event.paths.iter().any(|path| {
            base.starts_with(path)
                || path.strip_prefix(base).is_ok_and(|relative| {
                    relative.starts_with("mods") && mod_of(relative).is_none()
                })
        });
    let changed = event
        .paths
        .iter()
        .filter_map(|path| path.strip_prefix(base).ok())
        .filter(|path| watched(path))
        .map(Path::to_path_buf)
        .collect();
    (changed, rescan)
}

// Native callbacks cannot wake GPUI's deterministic test scheduler directly.
#[cfg(test)]
fn test_notifications(
    tx: async_channel::Sender<()>,
    executor: gpui::BackgroundExecutor,
) -> std::sync::mpsc::Sender<()> {
    let (pending, events) = std::sync::mpsc::channel();
    let clock = executor.clone();
    executor
        .spawn(async move {
            while !tx.is_closed() {
                clock.timer(std::time::Duration::from_millis(10)).await;
                while let Ok(changed) = events.try_recv() {
                    if tx.try_send(changed).is_err() {
                        return;
                    }
                }
            }
        })
        .detach();
    pending
}

pub fn config_file(path: &Path) -> bool {
    matches!(
        path.to_str(),
        Some(
            "settings.json"
                | "keys.json"
                | "keybindings.json"
                | "keybindings.toml"
                | "programs.json"
        )
    )
}

fn watched(rel: &Path) -> bool {
    match rel.strip_prefix("mods") {
        Ok(path) => mod_file_counts(path.components()),
        Err(_) => config_file(rel) || rel.starts_with("layouts") || rel.starts_with("themes"),
    }
}

/// A change inside `mods/` that should reload a mod. The runtime writes its
/// typings and jsconfig into each mod on load, and editors drop hidden and
/// backup files: none of those are the mod's code.
fn mod_file_counts(rest: std::path::Components) -> bool {
    let mut rest = rest;
    let Some(name) = rest.next() else { return true };
    herdr_shell::application_file_counts(Path::new(name.as_os_str()))
        && herdr_shell::application_file_counts(rest.as_path())
}
