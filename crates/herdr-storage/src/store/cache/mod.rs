//! A mod store is read once on mount. Only complete, validated snapshots
//! enter the write queue. The host chooses how to run writes and wake waiters.
use super::{encode, load, persist};
use serde_json::Value as Json;
use std::{
    path::PathBuf,
    sync::{Arc, Weak},
};

type Values = serde_json::Map<String, Json>;
const MAX_FLUSH_WAITERS: usize = 1024;

pub struct Cache<W> {
    values: Result<Values, String>,
    disk: Option<Disk<W>>,
}

struct Disk<W> {
    path: PathBuf,
    revision: u64,
    dirty: Option<Arc<Vec<u8>>>,
    in_flight: Weak<u64>,
    paused: bool,
    waiting: Vec<(u64, W)>,
}

/// A single attempt to persist a revision. Dropping either stage releases
/// the reservation, so an abandoned job can be retried.
///
/// A previous revision cannot run again after a newer write.
/// ```compile_fail,E0382
/// # use herdr_storage::store::Cache;
/// # fn replay(cache: &mut Cache<()>) {
/// let write = cache.begin_write().unwrap();
/// let _done = write.persist();
/// let _replay = write.persist();
/// # }
/// ```
#[must_use = "finish the write or drop it to allow a retry"]
pub struct DiskWrite<Stage> {
    revision: Arc<u64>,
    stage: Stage,
}

pub struct Pending {
    path: PathBuf,
    body: Arc<Vec<u8>>,
}

pub struct Completed(Result<(), String>);

impl DiskWrite<Pending> {
    pub fn persist(self) -> DiskWrite<Completed> {
        DiskWrite {
            revision: self.revision,
            stage: Completed(persist(&self.stage.path, &self.stage.body)),
        }
    }
}

impl<W> Cache<W> {
    pub fn open(path: PathBuf) -> Self {
        Self {
            values: load(&path).map(Option::unwrap_or_default),
            disk: Some(Disk {
                path,
                revision: 0,
                dirty: None,
                in_flight: Weak::new(),
                paused: false,
                waiting: Vec::new(),
            }),
        }
    }

    pub fn in_memory() -> Self {
        Self {
            values: Ok(Values::new()),
            disk: None,
        }
    }

    pub fn values(&self) -> Result<&Values, String> {
        self.values.as_ref().map_err(Clone::clone)
    }

    pub fn set(&mut self, key: String, value: Json) -> Result<(), String> {
        let values = self.values.as_mut().map_err(|error| error.clone())?;
        let previous = values.insert(key.clone(), value);
        match encode(values) {
            Ok(snapshot) => {
                self.stage(snapshot);
                Ok(())
            }
            Err(error) => {
                if let Some(previous) = previous {
                    values.insert(key, previous);
                } else {
                    values.shift_remove(&key);
                }
                Err(error)
            }
        }
    }

    pub fn remove(&mut self, key: &str) -> Result<(), String> {
        let values = self.values.as_mut().map_err(|error| error.clone())?;
        if values.shift_remove(key).is_some() {
            let snapshot = encode(values)?;
            self.stage(snapshot);
        }
        Ok(())
    }

    pub fn clear(&mut self) -> Result<(), String> {
        let values = self.values.as_mut().map_err(|error| error.clone())?;
        if !values.is_empty() {
            values.clear();
            let snapshot = encode(values)?;
            self.stage(snapshot);
        }
        Ok(())
    }

    fn stage(&mut self, snapshot: Vec<u8>) {
        if let Some(disk) = &mut self.disk {
            disk.revision += 1;
            disk.dirty = Some(Arc::new(snapshot));
            disk.paused = false;
        }
    }

    pub fn begin_write(&mut self) -> Option<DiskWrite<Pending>> {
        let disk = self.disk.as_mut()?;
        if disk.paused || disk.in_flight.strong_count() != 0 {
            return None;
        }
        let stage = Pending {
            path: disk.path.clone(),
            body: disk.dirty.clone()?,
        };
        let revision = Arc::new(disk.revision);
        disk.in_flight = Arc::downgrade(&revision);
        Some(DiskWrite { stage, revision })
    }

    /// Check the limit before the host allocates a task. A clean file
    /// and a session store need no waiter.
    pub fn flush(&mut self) -> Result<Option<impl FnOnce(W) + '_>, String> {
        let Some(disk) = self.disk.as_mut().filter(|disk| disk.dirty.is_some()) else {
            return Ok(None);
        };
        if disk.waiting.len() >= MAX_FLUSH_WAITERS {
            return Err(format!(
                "localStorage.flush() exceeded the {MAX_FLUSH_WAITERS} pending-waiter limit"
            ));
        }
        Ok(Some(move |waiter| {
            disk.paused = false;
            disk.waiting.push((disk.revision, waiter));
        }))
    }

    /// Return waiters and their actual disk outcome. Waking a waiter can
    /// immediately mutate the same cache, so the caller releases its borrow first.
    pub fn finish_write(&mut self, write: DiskWrite<Completed>) -> (Vec<W>, Result<(), String>) {
        let Some(disk) = self
            .disk
            .as_mut()
            .filter(|disk| disk.in_flight.ptr_eq(&Arc::downgrade(&write.revision)))
        else {
            return (
                Vec::new(),
                Err("localStorage write belongs to a different cache".into()),
            );
        };
        let revision = *write.revision;
        let Completed(outcome) = write.stage;
        disk.in_flight = Weak::new();
        if revision == disk.revision {
            if outcome.is_ok() {
                disk.dirty = None;
            } else {
                // Only an explicit flush or a newer snapshot should retry.
                disk.paused = true;
            }
        }
        let count = disk
            .waiting
            .partition_point(|(requested, _)| *requested <= revision);
        let waiters = disk
            .waiting
            .drain(..count)
            .map(|(_, waiter)| waiter)
            .collect();
        (waiters, outcome)
    }
}

#[cfg(test)]
mod tests;
