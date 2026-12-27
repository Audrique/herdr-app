use super::{
    ApplicationGeneration, EntityCheckpoint, EntityHandle, EntityStore, Record, ScriptView,
    ShellRuntime, StoredRecord,
};
use gpui::Entity;
use std::{
    collections::HashMap,
    rc::{Rc, Weak},
};

/// The store-only half of releasing retained state.
///
/// Records are removed while the store is mutably borrowed, then this plan is
/// retired after that borrow has ended. In particular, `Entity::update` must
/// never run while `EntityStore`'s `RefCell` is borrowed.
pub(crate) struct EntityRelease {
    records: HashMap<EntityHandle, StoredRecord>,
}

impl EntityRelease {
    fn views(&self) -> impl Iterator<Item = (&Entity<ScriptView>, &Weak<ShellRuntime>)> {
        self.records
            .values()
            .filter_map(|stored| match &stored.record {
                Record::View { view, runtime } => Some((view, runtime)),
                _ => None,
            })
    }

    pub(crate) fn contains(&self, handle: EntityHandle) -> bool {
        self.records.contains_key(&handle)
    }

    fn cancel_owned_work(&self) {
        for (view, runtime) in self.views() {
            if let Some(runtime) = runtime.upgrade() {
                runtime.retire_view_callbacks(view.entity_id());
                crate::quickjs::cancel_view_tasks(&runtime, view.entity_id());
            }
        }
    }

    /// Makes every released view inert before the plan and its records drop.
    pub(crate) fn retire(self, cx: &mut impl gpui::AppContext) {
        self.cancel_owned_work();
        for (view, _) in self.views() {
            view.update(cx, |view, _| view.retire());
        }
    }

    /// Best-effort cleanup for `Drop` paths where GPUI provides no context.
    pub(crate) fn retire_without_context(self) {
        self.cancel_owned_work();
    }
}

impl EntityStore {
    /// Drops a handle. The entity itself is released when GPUI has no other
    /// owner.
    pub fn release(&mut self, handle: EntityHandle) -> bool {
        let Some(id) = self.entity_id(handle) else {
            return false;
        };
        let Some(record) = self.records.get(&id) else {
            return false;
        };
        if matches!(record.record, Record::View { .. }) {
            return false;
        }
        self.records.remove(&id).is_some()
    }

    /// Releases a retained view and everything created under its ownership.
    ///
    /// This is deliberately typed: retiring a view must synchronously clear
    /// its snapshots and callback generations even if GPUI still holds the
    /// entity for a rendered frame.
    pub(crate) fn release_view(&mut self, handle: EntityHandle) -> Option<EntityRelease> {
        let id = self.entity_id(handle)?;
        let Some(Record::View { view, .. }) = self.records.get(&id).map(|stored| &stored.record)
        else {
            return None;
        };

        // A retired view owns its descendants, including controls created by
        // later events. Discover the tree before dropping any GPUI entities.
        let mut children = HashMap::<_, Vec<_>>::new();
        for (&id, record) in &self.records {
            if let Some(owner) = record.owner {
                children.entry(owner).or_default().push(id);
            }
        }
        let mut owners = vec![view.entity_id()];
        let mut removed = vec![id];
        while let Some(owner) = owners.pop() {
            if let Some(ids) = children.remove(&owner) {
                for child in ids {
                    if let Record::View { view, .. } = &self.records[&child].record {
                        owners.push(view.entity_id());
                    }
                    removed.push(child);
                }
            }
        }
        Some(self.take_records(removed))
    }

    pub fn clear(&mut self) {
        self.records.clear();
    }

    pub(crate) fn release_application(
        &mut self,
        application: &Rc<ApplicationGeneration>,
    ) -> EntityRelease {
        let removed = self.records.iter().filter_map(|(id, stored)| {
            stored
                .application
                .as_ref()
                .is_some_and(|owner| Rc::ptr_eq(owner, application))
                .then_some(*id)
        });
        self.take_records(removed.collect())
    }

    pub(crate) fn checkpoint(&self) -> EntityCheckpoint {
        EntityCheckpoint {
            next_id: self.next_id,
        }
    }

    pub(crate) fn rollback(&mut self, checkpoint: EntityCheckpoint) -> EntityRelease {
        let removed = self
            .records
            .keys()
            .copied()
            .filter(|id| *id >= checkpoint.next_id)
            .collect();
        self.take_records(removed)
    }

    fn take_records(&mut self, ids: Vec<u32>) -> EntityRelease {
        let records = ids
            .into_iter()
            .filter_map(|id| {
                let record = self.records.remove(&id)?;
                Some((self.handle(id), record))
            })
            .collect();
        EntityRelease { records }
    }
}
