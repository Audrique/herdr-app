//! One native worker per canonical folder, shared by all watchFolder calls.
//! Hold the registry only while subscribing or delivering. Git and recursive
//! watch installation can take seconds and must never stall unrelated folders.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(test)]
mod tests;
mod worker;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};

const MAX_FOLDERS: usize = 64;
const MAX_PENDING: usize = 1024;
type Batch = Arc<[PathBuf]>;
type Startup = OnceLock<Result<(), String>>;
type Registry = HashMap<PathBuf, Folder>;

#[derive(Default)]
struct Folder {
    startup: Arc<Startup>,
    waiters: Vec<async_channel::Sender<Batch>>,
    pending: HashSet<PathBuf>,
}

fn folders() -> MutexGuard<'static, Registry> {
    static ALL: OnceLock<Mutex<Registry>> = OnceLock::new();
    let registry = ALL.get_or_init(Default::default);
    registry.lock().unwrap_or_else(|poisoned| {
        tracing::warn!("recovering poisoned folder watch registry");
        registry.clear_poison();
        poisoned.into_inner()
    })
}

fn reclaim_idle(all: &mut Registry) {
    all.retain(|_, folder| {
        folder.waiters.retain(|waiter| !waiter.is_closed());
        !folder.waiters.is_empty()
    });
}

fn add_pending(
    pending: &mut HashSet<PathBuf>,
    root: &Path,
    paths: impl IntoIterator<Item = PathBuf>,
) {
    if pending.contains(root) {
        return;
    }
    for path in paths {
        if path == root || (pending.insert(path) && pending.len() > MAX_PENDING) {
            // A root invalidation supersedes all detail and never loses a path silently.
            pending.clear();
            pending.insert(root.to_owned());
            return;
        }
    }
}

struct Worker {
    root: PathBuf,
    owner: Weak<Startup>,
}

impl Worker {
    fn new(root: &Path, owner: &Arc<Startup>) -> Self {
        Self {
            root: root.to_owned(),
            owner: Arc::downgrade(owner),
        }
    }

    fn owns(&self, folder: &Folder) -> bool {
        self.owner.ptr_eq(&Arc::downgrade(&folder.startup))
    }

    fn deliver(&self, paths: HashSet<PathBuf>) -> bool {
        let mut all = folders();
        let Some(folder) = all.get_mut(&self.root).filter(|f| self.owns(f)) else {
            return false;
        };
        add_pending(&mut folder.pending, &self.root, paths);
        folder.waiters.retain(|w| !w.is_closed());
        if !folder.waiters.is_empty() {
            let paths: Batch = folder.pending.drain().collect();
            for w in folder.waiters.drain(..) {
                let _ = w.try_send(paths.clone());
            }
        }
        true
    }
}

// Release waiters on every exit, including a failed startup or rescan.
// A replacement at the same path has a different owner.
impl Drop for Worker {
    fn drop(&mut self) {
        let mut all = folders();
        if all.get(&self.root).is_some_and(|f| self.owns(f)) {
            all.remove(&self.root);
        }
    }
}

enum Subscription {
    Ready(Batch),
    Waiting(FolderWait),
}

fn subscribe(root: &Path) -> Result<Subscription, String> {
    let mut all = folders();
    if all.len() >= MAX_FOLDERS && !all.contains_key(root) {
        reclaim_idle(&mut all);
        if all.len() >= MAX_FOLDERS {
            return Err(format!("already watching {MAX_FOLDERS} folders"));
        }
    }
    let folder = all.entry(root.to_owned()).or_default();
    if !folder.pending.is_empty() {
        return Ok(Subscription::Ready(folder.pending.drain().collect()));
    }
    folder.waiters.retain(|w| !w.is_closed());
    let (tx, rx) = async_channel::bounded(1);
    let waiting = FolderWait {
        root: root.to_owned(),
        sender: tx.downgrade(),
        receiver: rx,
    };
    folder.waiters.push(tx);
    let startup = folder.startup.clone();
    drop(all);

    startup
        .get_or_init(|| Worker::new(root, &startup).start())
        .clone()?;
    Ok(Subscription::Waiting(waiting))
}

// A strong sender in the future would prevent a failed worker from waking it.
struct FolderWait {
    root: PathBuf,
    sender: async_channel::WeakSender<Batch>,
    receiver: async_channel::Receiver<Batch>,
}

impl Drop for FolderWait {
    fn drop(&mut self) {
        let Some(sender) = self.sender.upgrade() else {
            return;
        };
        let mut all = folders();
        if let Some(folder) = all.get_mut(&self.root) {
            let count = folder.waiters.len();
            folder.waiters.retain(|w| !w.same_channel(&sender));
            if count != 0 && folder.waiters.is_empty() {
                all.remove(&self.root);
            }
        }
    }
}

/// The next changes under `path` (recursive), as absolute paths: at once if
/// some came since the last call, else when the next batch lands.
pub async fn next_change(path: String) -> Result<Vec<String>, String> {
    let host = crate::platform::wsl::host_path_if_active(Path::new(&path))?;
    let root = host.canonicalize().map_err(|e| format!("{path}: {e}"))?;
    let guest = crate::platform::wsl::active().is_some()
        && path.starts_with('/')
        && !path.starts_with("//");
    let paths = match subscribe(&root)? {
        Subscription::Ready(paths) => paths,
        Subscription::Waiting(wait) => wait
            .receiver
            .recv()
            .await
            .map_err(|_| "stopped watching".to_owned())?,
    };
    if !guest {
        return Ok(paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect());
    }
    let mut changed = Vec::with_capacity(paths.len());
    for host in paths.iter() {
        let Ok(relative) = host.strip_prefix(&root) else {
            return Ok(vec![path]);
        };
        if relative.as_os_str().is_empty() {
            return Ok(vec![path]);
        }
        let relative = relative.to_string_lossy().replace('\\', "/");
        changed.push(format!("{}/{}", path.trim_end_matches('/'), relative));
    }
    Ok(changed)
}
