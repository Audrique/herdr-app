use super::descriptors::RetainedState;
use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;

pub(crate) const MAX_RETAINED_COMPONENT_STATES: usize = 4096;

#[derive(Default)]
pub(crate) struct RetainedStateStore {
    next_handle: u64,
    values: HashMap<u64, RetainedStateEntry>,
}

struct RetainedStateEntry {
    kind: &'static str,
    owner: Option<Rc<crate::runtime::ApplicationGeneration>>,
    value: RetainedState,
}

impl RetainedStateStore {
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.values.len()
    }
    pub fn insert(
        &mut self,
        kind: &'static str,
        owner: Option<Rc<crate::runtime::ApplicationGeneration>>,
        value: RetainedState,
    ) -> Result<u64, String> {
        if owner.as_ref().is_some_and(|owner| !owner.is_active()) {
            return Err("retained component state owner has already been released".into());
        }
        if self.values.len() >= MAX_RETAINED_COMPONENT_STATES {
            return Err(format!(
                "retained component state limit ({MAX_RETAINED_COMPONENT_STATES}) reached"
            ));
        }
        let handle = self.next_handle;
        self.next_handle = self
            .next_handle
            .checked_add(1)
            .ok_or_else(|| "retained component state handle space exhausted".to_owned())?;
        self.values
            .insert(handle, RetainedStateEntry { kind, owner, value });
        Ok(handle)
    }

    pub fn kind(&self, handle: u64) -> Option<&'static str> {
        self.values.get(&handle).and_then(|entry| {
            entry
                .owner
                .as_ref()
                .is_none_or(|owner| owner.is_active())
                .then_some(entry.kind)
        })
    }

    pub fn with<T: Any, R>(
        &self,
        handle: u64,
        kind: &'static str,
        body: impl FnOnce(&T) -> R,
    ) -> anyhow::Result<R> {
        let entry = self
            .values
            .get(&handle)
            .ok_or_else(|| anyhow::anyhow!("retained state handle has been released"))?;
        anyhow::ensure!(
            entry.owner.as_ref().is_none_or(|owner| owner.is_active()),
            "retained state owner has been released"
        );
        anyhow::ensure!(
            entry.kind == kind,
            "retained state kind mismatch: expected `{kind}`, found `{}`",
            entry.kind
        );
        let value = entry.value.downcast_ref::<T>().ok_or_else(|| {
            anyhow::anyhow!("adapter state type does not match registered kind `{kind}`")
        })?;
        Ok(body(value))
    }

    pub fn with_mut<T: Any, R>(
        &mut self,
        handle: u64,
        kind: &'static str,
        body: impl FnOnce(&mut T) -> R,
    ) -> anyhow::Result<R> {
        let entry = self
            .values
            .get_mut(&handle)
            .ok_or_else(|| anyhow::anyhow!("retained state handle has been released"))?;
        anyhow::ensure!(
            entry.owner.as_ref().is_none_or(|owner| owner.is_active()),
            "retained state owner has been released"
        );
        anyhow::ensure!(
            entry.kind == kind,
            "retained state kind mismatch: expected `{kind}`, found `{}`",
            entry.kind
        );
        let value = entry.value.downcast_mut::<T>().ok_or_else(|| {
            anyhow::anyhow!("adapter state type does not match registered kind `{kind}`")
        })?;
        Ok(body(value))
    }

    pub fn release_application(&mut self, application: &Rc<crate::runtime::ApplicationGeneration>) {
        self.values.retain(|_, entry| {
            !entry
                .owner
                .as_ref()
                .is_some_and(|owner| Rc::ptr_eq(owner, application))
        });
    }
}
