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
    in_flight: Weak<PendingWrite>,
    paused: bool,
    waiting: Vec<(u64, W)>,
}

/// Keep this ticket until completion. Dropping abandoned work lets the
/// next mutation or flush start a write without an explicit cancellation.
pub struct PendingWrite {
    path: PathBuf,
    revision: u64,
    body: Arc<Vec<u8>>,
}

impl PendingWrite {
    pub fn persist(&self) -> Result<(), String> {
        persist(&self.path, &self.body)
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

    pub fn begin_write(&mut self) -> Option<Arc<PendingWrite>> {
        let disk = self.disk.as_mut()?;
        if disk.paused || disk.in_flight.strong_count() != 0 {
            return None;
        }
        let write = Arc::new(PendingWrite {
            path: disk.path.clone(),
            revision: disk.revision,
            body: disk.dirty.clone()?,
        });
        disk.in_flight = Arc::downgrade(&write);
        Some(write)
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

    /// Return the affected waiters. Waking them can immediately mutate this cache.
    #[must_use]
    pub fn finish_write(&mut self, write: &Arc<PendingWrite>, success: bool) -> Vec<W> {
        let Some(disk) = &mut self.disk else {
            return vec![];
        };
        if !disk.in_flight.ptr_eq(&Arc::downgrade(write)) {
            return vec![];
        }
        disk.in_flight = Weak::new();
        if write.revision == disk.revision {
            if success {
                disk.dirty = None;
            } else {
                // Only an explicit flush or a newer snapshot should retry.
                disk.paused = true;
            }
        }
        let count = disk
            .waiting
            .partition_point(|(revision, _)| *revision <= write.revision);
        disk.waiting
            .drain(..count)
            .map(|(_, waiter)| waiter)
            .collect()
    }
}

#[cfg(test)]
mod tests;
