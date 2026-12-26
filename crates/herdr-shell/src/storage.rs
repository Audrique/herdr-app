//! Per-policy mod state. Reads in render use the warm cache. Mutations
//! advance a revision, and each flush waits for its own revision. Only
//! one write may be in flight, including while a newer revision is dirty.
use std::path::PathBuf;

use serde_json::Value as Json;

#[cfg(test)]
use herdr_storage::store::{MAX_STORE_BYTES, MAX_STORE_KEYS, MAX_STORE_VALUE_BYTES};
const MAX_FLUSH_WAITERS: usize = 1024;

/// Settles a `flush` once the revision it is waiting for reaches the disk.
///
/// A boxed closure rather than anything engine-shaped: the store is above the
/// seam and must not know what a promise is.
pub type Settle = Box<dyn FnOnce(Result<(), String>)>;

/// A waiter with its outcome already decided, ready to be called.
///
/// The store hands these back instead of calling them, because settling a
/// `flush` re-enters script — which may call `localStorage.setItem` — and the store is
/// borrowed for as long as the method that decided the outcome is running.
pub type Wake = Box<dyn FnOnce()>;

pub struct Storage {
    pub(crate) path: PathBuf,
    /// Whether anything here reaches a disk.
    ///
    /// `sessionStorage` is the same store with this off: the Web Storage API
    /// gives the two the same surface and distinguishes them only by how long
    /// they last, which is exactly the difference between having a file and
    /// not having one. Deno draws the same line — one SQLite database on disk,
    /// one in memory — and so does Node, whose `sessionStorage` is process-only
    /// while `localStorage` needs `--localstorage-file`.
    persisted: bool,
    values: Option<serde_json::Map<String, Json>>,
    /// The outcome of the read done when the path was set, so the first script
    /// call gets the answer rather than the syscall.
    pub(crate) warm: Option<Result<serde_json::Map<String, Json>, String>>,
    /// The version of what is in memory. Bumped by every mutation.
    revision: u64,
    /// The highest revision known to have reached the disk.
    written: u64,
    /// The revision a write now on its way to the disk will land, if there is
    /// one. At most one at a time: two concurrent writes share `<path>.tmp` and
    /// land in whatever order the disk chooses, so the older can finish last
    /// and undo the newer.
    in_flight: Option<u64>,
    /// A revision whose persistence attempt failed. It remains dirty, but the
    /// completion callback must not immediately retry it in a tight loop. A
    /// later mutation has a newer revision; an explicit `flush` clears this
    /// pause because the caller is deliberately asking to try again.
    failed: Option<u64>,
    /// `flush` callers, each waiting for a revision.
    waiting: Vec<(u64, Settle)>,
    /// Waiters that an encode failure settled, parked for the driver to collect.
    stalled: Vec<Wake>,
}

/// A write the host should perform, and the revision it will land.
///
/// Returned rather than performed because the store cannot spawn: it is a plain
/// data structure above the seam, and the executor lives below it.
pub struct PendingWrite {
    revision: u64,
    path: PathBuf,
    body: Vec<u8>,
}

impl PendingWrite {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn into_parts(self) -> (PathBuf, Vec<u8>) {
        (self.path, self.body)
    }
}

impl Storage {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            persisted: true,
            values: None,
            warm: None,
            revision: 0,
            written: 0,
            in_flight: None,
            failed: None,
            waiting: Vec::new(),
            stalled: Vec::new(),
        }
    }

    /// The store behind `sessionStorage`: it starts empty, never reads a file
    /// and never writes one, so it is gone with the process.
    pub fn in_memory() -> Self {
        Self {
            values: Some(serde_json::Map::new()),
            persisted: false,
            ..Self::new(PathBuf::new())
        }
    }

    /// Loads on first use. A missing file is an empty store — a first run is
    /// not an error. A malformed file is an error, because silently discarding
    /// a user's settings is worse than refusing to start.
    pub fn values(&mut self) -> Result<&mut serde_json::Map<String, Json>, String> {
        if self.values.is_none() {
            // Whatever [`set_storage_path`] read at start-up. The fallback covers
            // a host that never called it, which is already an error the store
            // reports elsewhere — it must not also become a panic.
            let loaded = match self.warm.take() {
                Some(loaded) => loaded,
                None => self.load(),
            };
            self.values = Some(loaded?);
        }
        Ok(self.values.as_mut().expect("just populated"))
    }

    /// Records that the values changed. What makes the change reach the disk is
    /// the host driving [`Storage::begin_write`] afterwards.
    pub fn touch(&mut self) {
        self.revision += 1;
    }

    pub fn set(&mut self, key: String, value: Json) -> Result<(), String> {
        let values = self.values()?;
        let previous = values.insert(key.clone(), value);
        if let Err(error) = herdr_storage::store::encode(values) {
            if let Some(previous) = previous {
                values.insert(key, previous);
            } else {
                values.remove(&key);
            }
            return Err(error);
        }
        self.touch();
        Ok(())
    }

    /// Whether memory is ahead of the disk.
    pub fn is_dirty(&self) -> bool {
        // A store with no file is never behind one: `flush` on `sessionStorage`
        // resolves at once rather than waiting for a write that will not happen.
        self.persisted && self.revision > self.written
    }

    /// Whether every write so far has already reached the disk.
    pub fn is_settled(&self) -> bool {
        !self.is_dirty() && self.in_flight.is_none()
    }

    /// Reads the file. A missing one is an empty store — a first run is not an
    /// error. A malformed one is an error, because silently discarding a user's
    /// settings is worse than refusing to start.
    pub fn load(&self) -> Result<serde_json::Map<String, Json>, String> {
        Ok(herdr_storage::store::load(&self.path)?.unwrap_or_default())
    }

    /// The next write to perform, if there is one and nothing is in flight.
    ///
    /// Encoding stays on this thread because it reads the cache, which does not
    /// leave it; only the bytes travel.
    pub fn begin_write(&mut self) -> Option<PendingWrite> {
        if self.in_flight.is_some() || !self.is_dirty() || self.failed == Some(self.revision) {
            return None;
        }

        let revision = self.revision;
        match self.encode() {
            Ok(Some(body)) => {
                self.in_flight = Some(revision);
                Some(PendingWrite {
                    revision,
                    path: self.path.clone(),
                    body,
                })
            }
            // Nothing has been read or written, so there is nothing to land.
            // Marking it written stops a flush from waiting for a write that
            // will never happen.
            Ok(None) => {
                self.written = revision;
                None
            }
            Err(error) => {
                tracing::error!("{error}");
                // Not retried: the same values would fail to encode again, and
                // a waiter for this revision would hang for ever.
                self.written = revision;
                self.stalled = self.settle_up_to(revision, &Err(error));
                None
            }
        }
    }

    /// Waiters an encode failure inside [`Storage::begin_write`] left to settle.
    ///
    /// That method has no room to return them — its return value is the write —
    /// so they are parked here and collected by the same driver, one step later.
    #[must_use = "the waiters have to be settled once the store is no longer borrowed"]
    pub fn take_stalled(&mut self) -> Vec<Wake> {
        std::mem::take(&mut self.stalled)
    }

    /// Records the outcome of the write [`Storage::begin_write`] handed out.
    ///
    /// Returns the `flush` calls this write settles. They are returned rather
    /// than called because settling one re-enters script, which may call
    /// `localStorage.setItem` — and the store is borrowed for the length of this
    /// method.
    #[must_use = "the waiters have to be settled once the store is no longer borrowed"]
    pub fn finish_write(&mut self, revision: u64, result: Result<(), String>) -> Vec<Wake> {
        if self.in_flight == Some(revision) {
            self.in_flight = None;
        }

        if let Err(error) = &result {
            // The revision did not land. Its waiters are settled with the
            // failure rather than left pending, because the next write carries a
            // higher revision and would never satisfy them.
            tracing::error!("the store could not be written: {error}");
            self.failed = Some(revision);
        } else {
            self.written = self.written.max(revision);
            if self.failed.is_some_and(|failed| failed <= revision) {
                self.failed = None;
            }
        }

        self.settle_up_to(revision, &result)
    }

    /// Releases a write that was never started, so the queue does not stall.
    pub fn abort_write(&mut self, revision: u64) {
        if self.in_flight == Some(revision) {
            self.in_flight = None;
        }
    }

    /// Waits for everything written so far to reach the disk.
    ///
    /// Settles `settle` immediately when it already has. Returns it unused in
    /// that case so the caller settles it outside the borrow, for the same
    /// reason [`Storage::finish_write`] returns rather than calls.
    #[must_use = "an already-satisfied waiter still has to be settled"]
    pub fn wait(&mut self, settle: Settle) -> Result<Option<Settle>, String> {
        if !self.is_dirty() && self.in_flight.is_none() {
            return Ok(Some(settle));
        }
        if self.waiting.len() == MAX_FLUSH_WAITERS {
            return Err(format!(
                "localStorage.flush() exceeded the {MAX_FLUSH_WAITERS} pending-waiter limit"
            ));
        }
        if self.in_flight.is_none() && self.failed == Some(self.revision) {
            self.failed = None;
        }
        self.waiting.push((self.revision, settle));
        Ok(None)
    }

    pub fn ensure_waiter_capacity(&self) -> Result<(), String> {
        if self.is_dirty() && self.waiting.len() == MAX_FLUSH_WAITERS {
            return Err(format!(
                "localStorage.flush() exceeded the {MAX_FLUSH_WAITERS} pending-waiter limit"
            ));
        }
        Ok(())
    }

    fn settle_up_to(&mut self, revision: u64, outcome: &Result<(), String>) -> Vec<Wake> {
        let mut ready = Vec::new();
        let mut still_waiting = Vec::new();
        for (wanted, settle) in self.waiting.drain(..) {
            if wanted <= revision {
                let outcome = outcome.clone();
                ready.push(Box::new(move || settle(outcome)) as Wake);
            } else {
                still_waiting.push((wanted, settle));
            }
        }
        self.waiting = still_waiting;
        ready
    }

    fn encode(&self) -> Result<Option<Vec<u8>>, String> {
        self.values
            .as_ref()
            .map(herdr_storage::store::encode)
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use super::*;

    fn store() -> Storage {
        let mut store = Storage::new(std::env::temp_dir().join("gpui-shell-store-test.json"));
        store.warm = Some(Ok(serde_json::Map::new()));
        // Populates the cache, so `encode` has something to hand out.
        store.values().expect("the warm read succeeds");
        store
    }

    /// The bug a `dirty` flag could not see: a change made *while* a write is on
    /// its way has to be written after it.
    #[test]
    fn a_mutation_during_a_write_is_written_by_the_next_one() {
        let mut store = store();

        store.touch();
        let first = store.begin_write().expect("the first write");
        assert_eq!(first.revision(), 1);

        // The user changes something else before the disk has answered.
        store.touch();
        assert!(
            store.begin_write().is_none(),
            "a second write must not run beside the first"
        );

        assert!(store.finish_write(1, Ok(())).is_empty());
        let second = store
            .begin_write()
            .expect("the change made during the write");
        assert_eq!(second.revision(), 2);
    }

    #[test]
    fn a_store_with_nothing_left_to_write_starts_no_write() {
        let mut store = store();
        assert!(store.begin_write().is_none());

        store.touch();
        let pending = store.begin_write().expect("the write");
        assert!(store.finish_write(pending.revision(), Ok(())).is_empty());
        assert!(!store.is_dirty());
        assert!(store.begin_write().is_none());
    }

    /// `flush` is a barrier, not a second writer: it resolves when the revision
    /// it was called at reaches the disk.
    #[test]
    fn flush_waits_for_the_write_in_flight_rather_than_racing_it() {
        let mut store = store();
        store.touch();
        let pending = store.begin_write().expect("the write");

        let settled = Rc::new(Cell::new(None));
        let record = settled.clone();
        assert!(
            store
                .wait(Box::new(move |outcome| record.set(Some(outcome))))
                .expect("within waiter limit")
                .is_none(),
            "a flush with a write in flight has to wait"
        );
        assert!(settled.take().is_none(), "nothing has reached the disk yet");

        let woken = store.finish_write(pending.revision(), Ok(()));
        assert_eq!(woken.len(), 1);
        for wake in woken {
            wake();
        }
        assert_eq!(settled.take(), Some(Ok(())));
    }

    #[test]
    fn flush_resolves_at_once_when_the_disk_is_already_current() {
        let mut store = store();
        let settle = store.wait(Box::new(|_| {})).expect("within waiter limit");
        assert!(settle.is_some(), "nothing to wait for");
    }

    /// A failed write must settle its waiters rather than leave them pending:
    /// the next write carries a higher revision and would never satisfy them.
    #[test]
    fn a_failed_write_rejects_the_flush_that_was_waiting_for_it() {
        let mut store = store();
        store.touch();
        let pending = store.begin_write().expect("the write");

        let settled = Rc::new(Cell::new(None));
        let record = settled.clone();
        assert!(
            store
                .wait(Box::new(move |outcome| record.set(Some(outcome))))
                .expect("within waiter limit")
                .is_none()
        );

        for wake in store.finish_write(pending.revision(), Err("disk is full".to_owned())) {
            wake();
        }
        assert_eq!(settled.take(), Some(Err("disk is full".to_owned())));

        // The revision never landed, so it remains dirty, but its automatic
        // completion must not immediately drive the same failing write again.
        assert!(store.is_dirty());
        assert!(
            store.begin_write().is_none(),
            "the failed revision should park until new intent retries it"
        );

        // A later mutation is new intent and carries a newer revision.
        store.touch();
        assert_eq!(
            store
                .begin_write()
                .expect("the later mutation retries")
                .revision(),
            2
        );
    }

    /// A write that is never started must release the queue, or every later one
    /// waits behind a write that does not exist.
    #[test]
    fn an_abandoned_write_releases_the_queue() {
        let mut store = store();
        store.touch();
        let pending = store.begin_write().expect("the write");
        store.abort_write(pending.revision());

        assert!(store.begin_write().is_some(), "the queue has to move again");
    }

    #[test]
    fn warm_load_refuses_an_oversized_store() {
        let directory =
            std::env::temp_dir().join(format!("gpui-shell-oversized-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("directory");
        let path = directory.join("store.json");
        let file = std::fs::File::create(&path).expect("store");
        file.set_len(MAX_STORE_BYTES + 1).expect("sparse store");

        let error = Storage::new(path)
            .load()
            .expect_err("oversized store must fail");
        assert!(
            error.contains("store") && error.contains("limit"),
            "{error}"
        );
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn warm_load_validates_key_count_and_value_size() {
        let directory = std::env::temp_dir().join(format!(
            "gpui-shell-invalid-store-shape-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("directory");
        let path = directory.join("store.json");

        let too_many: serde_json::Map<String, Json> = (0..=MAX_STORE_KEYS)
            .map(|index| (index.to_string(), Json::Bool(true)))
            .collect();
        std::fs::write(
            &path,
            serde_json::to_vec(&too_many).expect("encode fixture"),
        )
        .expect("write fixture");
        let error = Storage::new(path.clone()).load().expect_err("key limit");
        assert!(error.contains("key limit"), "{error}");

        let oversized = serde_json::json!({
            "huge": "x".repeat(MAX_STORE_VALUE_BYTES + 1)
        });
        std::fs::write(
            &path,
            serde_json::to_vec(&oversized).expect("encode fixture"),
        )
        .expect("write fixture");
        let error = Storage::new(path).load().expect_err("value limit");
        assert!(error.contains("per-value limit"), "{error}");
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn failed_replacement_keeps_the_old_value_and_revision() {
        let mut state = store();
        state.set("pinned".into(), Json::Bool(true)).unwrap();
        let revision = state.revision;
        let oversized = Json::String("x".repeat(MAX_STORE_VALUE_BYTES + 1));
        assert!(state.set("pinned".into(), oversized.clone()).is_err());
        assert!(state.set("new".into(), oversized).is_err());
        assert_eq!(state.revision, revision);
        let values = state.values().unwrap();
        assert_eq!(values.len(), 1);
        assert_eq!(values["pinned"], true);
    }

    #[test]
    fn store_rejects_too_many_keys_and_an_oversized_value() {
        let mut many_keys = store();
        for index in 0..MAX_STORE_KEYS {
            many_keys
                .set(index.to_string(), Json::Bool(true))
                .expect("within key limit");
        }
        let error = many_keys
            .set("one-too-many".into(), Json::Bool(true))
            .expect_err("key limit");
        assert!(error.contains("key limit"), "{error}");

        let mut store = store();
        let error = store
            .set(
                "huge".into(),
                Json::String("x".repeat(MAX_STORE_VALUE_BYTES + 1)),
            )
            .expect_err("value limit");
        assert!(error.contains("per-value limit"), "{error}");
    }

    #[test]
    fn flush_waiters_are_bounded() {
        let mut store = store();
        store.touch();
        for _ in 0..MAX_FLUSH_WAITERS {
            assert!(
                store
                    .wait(Box::new(|_| {}))
                    .expect("within limit")
                    .is_none()
            );
        }
        let error = match store.wait(Box::new(|_| {})) {
            Err(error) => error,
            Ok(_) => panic!("waiter limit must reject"),
        };
        assert!(error.contains("pending-waiter limit"), "{error}");
    }
}
