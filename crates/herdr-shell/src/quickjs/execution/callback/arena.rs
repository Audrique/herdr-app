//! JS registers callbacks while a description is open. Only publication makes
//! them callable. The last copy of the snapshot releases its own IDs.
use super::Handler;
use crate::{
    quickjs::ShellRuntime,
    runtime::ApplicationGeneration,
    view::{
        ScriptView,
        snapshot::RenderSnapshot,
        spec::{CallbackId, SpecArena, SpecRoot},
    },
};
use gpui::{Entity, WeakEntity};
use std::{
    collections::HashMap,
    ops::Range,
    rc::{Rc, Weak},
};

#[derive(Clone)]
pub(in crate::quickjs) struct CallbackEntry {
    pub(in crate::quickjs) value: Handler,
    pub(in crate::quickjs) view: Option<WeakEntity<ScriptView>>,
    pub(in crate::quickjs) application: Option<Rc<ApplicationGeneration>>,
    pub(in crate::quickjs) registered_in: Option<u64>,
}

impl CallbackEntry {
    // Distinguish callbacks registered without a view from a released owner.
    pub(super) fn live_view(&self) -> Option<Option<Entity<ScriptView>>> {
        match &self.view {
            Some(view) => view.upgrade().map(Some),
            None => Some(None),
        }
    }
}

#[derive(Default)]
pub(in crate::quickjs) struct CallbackArena {
    next: CallbackId,
    staging: Option<Vec<(CallbackId, CallbackEntry)>>,
    live: HashMap<CallbackId, CallbackEntry>,
}

impl CallbackArena {
    pub(in crate::quickjs) fn push(&mut self, entry: CallbackEntry) -> Option<CallbackId> {
        let staged = self.staging.as_mut()?;
        let id = self.next;
        self.next = id.checked_add(1).expect("exhausted callback IDs");
        staged.push((id, entry));
        Some(id)
    }

    pub(in crate::quickjs) fn get(&self, id: CallbackId) -> Option<CallbackEntry> {
        self.live.get(&id).cloned()
    }

    pub(in crate::quickjs) fn remove_view(&mut self, id: gpui::EntityId) {
        let keep = |entry: &CallbackEntry| {
            entry
                .view
                .as_ref()
                .is_none_or(|owner| owner.entity_id() != id)
        };
        if let Some(staging) = &mut self.staging {
            staging.retain(|(_, entry)| keep(entry));
        }
        self.live.retain(|_, entry| keep(entry));
    }

    #[cfg(test)]
    pub(in crate::quickjs) fn len(&self) -> usize {
        self.live.len()
    }

    #[cfg(test)]
    pub(in crate::quickjs) fn ids(&self) -> Vec<CallbackId> {
        self.live.keys().copied().collect()
    }

    #[cfg(test)]
    pub(in crate::quickjs) fn is_building(&self) -> bool {
        self.staging.is_some()
    }
}

#[must_use = "a dropped recording discards its pending handlers"]
pub(crate) struct SnapshotRecording<'a>(&'a Rc<ShellRuntime>);

impl ShellRuntime {
    pub(crate) fn record_snapshot(self: &Rc<Self>) -> anyhow::Result<SnapshotRecording<'_>> {
        let mut arena = self.callbacks.borrow_mut();
        anyhow::ensure!(arena.staging.is_none(), "cannot nest callback recording");
        arena.staging = Some(Vec::new());
        Ok(SnapshotRecording(self))
    }
}

impl SnapshotRecording<'_> {
    pub(in crate::quickjs) fn retry(&self) {
        self.0
            .callbacks
            .borrow_mut()
            .staging
            .as_mut()
            .expect("open recording")
            .clear();
    }

    pub(crate) fn publish(self, root: SpecRoot, arena: SpecArena) -> RenderSnapshot {
        RenderSnapshot::new(root, arena, self.commit())
    }

    pub(in crate::quickjs) fn commit(self) -> SnapshotHandlers {
        let mut arena = self.0.callbacks.borrow_mut();
        let staged = arena.staging.take().expect("open recording");
        // Recordings cannot overlap. Retry discards the prefix without reusing IDs.
        let first = staged.first().map_or(arena.next, |(id, _)| *id);
        let ids = first..arena.next;
        arena.live.extend(staged);
        SnapshotHandlers {
            runtime: Rc::downgrade(self.0),
            ids,
        }
    }
}

impl Drop for SnapshotRecording<'_> {
    fn drop(&mut self) {
        self.0.callbacks.borrow_mut().staging.take();
    }
}

pub(crate) struct SnapshotHandlers {
    runtime: Weak<ShellRuntime>,
    ids: Range<CallbackId>,
}

impl Drop for SnapshotHandlers {
    fn drop(&mut self) {
        if !self.ids.is_empty()
            && let Some(runtime) = self.runtime.upgrade()
        {
            let mut arena = runtime.callbacks.borrow_mut();
            for id in self.ids.by_ref() {
                arena.live.remove(&id);
            }
        }
    }
}
