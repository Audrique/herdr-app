//! One in-memory map per Desktop. Saving never calls back into a mod.
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;

type Snapshot = Arc<Map<String, Value>>;

thread_local! {
    static SHARED: RefCell<Option<SharedStore>> = const { RefCell::new(None) };
}

fn with_shared<R>(f: impl FnOnce(&mut SharedStore) -> R) -> R {
    SHARED.with_borrow_mut(|slot| {
        f(slot.get_or_insert_with(|| {
            SharedStore::load(crate::workspace::app_dir().join("shared.json"))
        }))
    })
}

pub(super) fn use_memory() {
    SHARED.with_borrow_mut(|slot| *slot = Some(SharedStore::default()));
}

#[cfg(test)]
pub(super) fn load_fixture(path: PathBuf) {
    SHARED.with_borrow_mut(|slot| *slot = Some(SharedStore::load(path)));
}

pub(super) fn read<R>(key: &str, map: impl FnOnce(&Value) -> R) -> Option<R> {
    with_shared(|store| store.values.get(key).map(map))
}

pub fn shared(key: &str) -> Option<Value> {
    read(key, Value::clone)
}

pub(super) fn set(key: String, value: Value) -> bool {
    with_shared(|store| store.set(key, value))
}

/// Called after mod close handlers, so their last changes reach disk before exit.
pub fn finish_shared() {
    SHARED.with_borrow_mut(|slot| {
        if let Some(writer) = slot.as_mut().and_then(|store| store.writer.take()) {
            writer.finish();
        }
    });
}

#[derive(Default)]
struct SharedStore {
    values: Snapshot,
    path: Option<PathBuf>,
    writer: Option<Writer>,
}

impl SharedStore {
    fn load(path: PathBuf) -> Self {
        let mut writable = true;
        let values = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(values) => values,
                Err(error) => {
                    match herdr_storage::move_aside(&path, "corrupt") {
                        Ok(backup) => tracing::warn!(
                            "{} is invalid ({error}); kept in {}",
                            path.display(),
                            backup.display()
                        ),
                        Err(e) => {
                            writable = false;
                            tracing::warn!(
                                "{} is invalid ({error}); cannot keep it aside: {e}; shared persistence disabled",
                                path.display()
                            );
                        }
                    }
                    serde_json::Map::new()
                }
            },
            Err(error) => {
                if error.kind() != std::io::ErrorKind::NotFound {
                    writable = false;
                    tracing::warn!(
                        "cannot read {}: {error}; shared persistence disabled",
                        path.display()
                    );
                }
                serde_json::Map::new()
            }
        };
        Self {
            values: Arc::new(values),
            path: writable.then_some(path),
            writer: None,
        }
    }

    fn set(&mut self, key: String, value: Value) -> bool {
        if self.values.get(&key) == Some(&value) {
            return false;
        }
        Arc::make_mut(&mut self.values).insert(key, value);
        if let Some(path) = &self.path {
            self.writer
                .get_or_insert_with(|| Writer::open(path.clone()))
                .save(self.values.clone());
        }
        true
    }
}

struct Writer {
    sender: async_channel::Sender<Snapshot>,
    worker: JoinHandle<()>,
}

impl Writer {
    fn open(path: PathBuf) -> Self {
        Self::spawn(move |values| {
            let bytes = serde_json::to_vec(values).expect("shared values encode as JSON");
            if let Err(error) = herdr_storage::write_atomic(&path, bytes) {
                tracing::warn!("cannot write {}: {error}", path.display());
            }
        })
    }

    fn spawn(mut write: impl FnMut(&Map<String, Value>) + Send + 'static) -> Self {
        let (sender, receiver) = async_channel::bounded::<Snapshot>(1);
        let worker = std::thread::spawn(move || {
            while let Ok(values) = receiver.recv_blocking() {
                write(&values);
            }
        });
        Self { sender, worker }
    }

    fn save(&self, values: Snapshot) {
        // Every snapshot is complete. Only the newest needs to follow the write in flight.
        if self.sender.force_send(values).is_err() {
            tracing::warn!("shared writer stopped");
        }
    }

    fn finish(self) {
        drop(self.sender);
        if self.worker.join().is_err() {
            tracing::warn!("shared writer stopped before saving finished");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::set_shared;
    use super::*;
    use serde_json::json;

    #[test]
    fn slow_disk_keeps_one_pending_snapshot_and_drains_it_on_close() {
        let (saved, versions) = std::sync::mpsc::channel();
        let (release, stalled) = std::sync::mpsc::channel();
        let writer = Writer::spawn(move |values| {
            let revision = values["revision"].as_u64().unwrap();
            saved.send(revision).unwrap();
            if revision == 0 {
                stalled.recv().unwrap();
                assert_eq!(values["revision"], 0);
            }
        });
        let mut store = SharedStore {
            path: Some("unused".into()),
            writer: Some(writer),
            ..Default::default()
        };
        assert!(store.set("revision".into(), json!(0)));
        assert_eq!(versions.recv().unwrap(), 0);
        for revision in 1..=100 {
            assert!(store.set("revision".into(), json!(revision)));
        }
        assert!(!store.set("revision".into(), json!(100)));
        let writer = store.writer.unwrap();
        assert_eq!(writer.sender.len(), 1);
        release.send(()).unwrap();
        writer.finish();
        assert_eq!(versions.into_iter().collect::<Vec<_>>(), [100]);
    }

    #[test]
    fn shared_bursts_persist_only_complete_snapshots_and_finish_at_final_state() {
        let root = if cfg!(target_os = "linux") {
            crate::test_tmp()
        } else {
            std::env::temp_dir()
        };
        let dir = root.join(format!("herdr-shared-stress-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shared.json");
        let reading = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let reader = {
            let path = path.clone();
            let reading = reading.clone();
            std::thread::spawn(move || {
                while reading.load(std::sync::atomic::Ordering::Relaxed) {
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            serde_json::from_slice::<Value>(&bytes).unwrap();
                        }
                        // Windows refuses to open a file while a rename replaces it. The reader
                        // got no bytes, so that is not a torn snapshot.
                        Err(e)
                            if cfg!(windows)
                                && e.kind() == std::io::ErrorKind::PermissionDenied => {}
                        Err(e) => assert_eq!(e.kind(), std::io::ErrorKind::NotFound),
                    }
                    std::thread::yield_now();
                }
            })
        };
        let expected = std::thread::spawn(move || {
            load_fixture(path);
            for i in 0..2000 {
                set_shared(
                    "changing".into(),
                    json!("x".repeat(if i % 2 == 0 { 16000 } else { 3 })),
                );
                set_shared("revision".into(), json!(i));
            }
            set_shared("final".into(), json!(true));
            finish_shared();
            with_shared(|s| s.values.clone())
        })
        .join()
        .unwrap();
        reading.store(false, std::sync::atomic::Ordering::Relaxed);
        reader.join().unwrap();
        let actual: serde_json::Map<String, Value> =
            serde_json::from_slice(&std::fs::read(dir.join("shared.json")).unwrap()).unwrap();
        assert_eq!(actual, *expected);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn corrupt_shared_file_is_kept_before_starting_empty() {
        let root = if cfg!(target_os = "linux") {
            crate::test_tmp()
        } else {
            std::env::temp_dir()
        };
        let dir = root.join(format!("herdr-shared-corrupt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shared.json");
        let corrupt = b"{\"kept\":true} old snapshot tail";
        std::fs::write(&path, corrupt).unwrap();
        let store = SharedStore::load(path.clone());
        assert!(store.values.is_empty());
        assert_eq!(store.path.as_ref(), Some(&path));
        assert!(!path.exists());
        let backup = std::fs::read_dir(&dir)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert!(
            backup
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("shared.json.corrupt-")
        );
        assert_eq!(std::fs::read(&backup).unwrap(), corrupt);
        herdr_storage::write_atomic(&path, "{}").unwrap();
        assert_eq!(std::fs::read(backup).unwrap(), corrupt);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
