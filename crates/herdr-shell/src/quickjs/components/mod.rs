pub(in crate::quickjs) mod exports;

pub(in crate::quickjs) mod callbacks;
pub(in crate::quickjs) mod data;
pub(in crate::quickjs) mod validation;
use crate::quickjs::ShellRuntime;
use crate::runtime::entities::EntityHandle;
use crate::runtime::scope::ScopePhase;
use crate::runtime::{ApplicationGeneration, scope};
use anyhow::anyhow;
use gpui::{App, Window};
use std::rc::Rc;

/// A value a script cannot derive, proving that a retained-state handle came
/// from this runtime's own component module.
///
/// Retained state travels as an ordinary object, the way elements and entities
/// already do, so the proof is what separates a handle the module produced from
/// one a script wrote by hand. That means it must not be reconstructible from
/// anything a script can observe — a process id, a clock, a counter — so it
/// comes from `RandomState`'s OS-seeded keys, the same secret Rust relies on to
/// keep hash maps from being collided on purpose.
pub(in crate::quickjs) fn random_component_state_proof() -> String {
    use std::hash::{BuildHasher as _, Hasher as _, RandomState};

    let mut proof = String::from("gpui-shell-state-");
    for round in 0..2u64 {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u64(round);
        proof.push_str(&format!("{:016x}", hasher.finish()));
    }
    proof
}

impl ShellRuntime {
    pub(crate) fn component_entity_kind(&self, handle: EntityHandle) -> Option<&'static str> {
        self.entities.borrow().kind(handle)
    }

    pub(crate) fn with_component_state<T: std::any::Any, R>(
        &self,
        handle: u64,
        kind: &'static str,
        body: impl FnOnce(&T) -> R,
    ) -> anyhow::Result<R> {
        self.flush_component_state_releases();
        let result = self
            .component_states
            .try_borrow()
            .map_err(|_| anyhow!("retained component state is already mutably borrowed"))?
            .with(handle, kind, body);
        self.flush_component_state_releases();
        result
    }

    pub(crate) fn update_component_state<T: std::any::Any, R>(
        self: &Rc<Self>,
        handle: u64,
        kind: &'static str,
        window: &mut Window,
        cx: &mut App,
        body: impl FnOnce(&mut T, &mut Window, &mut App) -> R,
    ) -> anyhow::Result<R> {
        anyhow::ensure!(
            !matches!(
                scope::current_phase(),
                Some(ScopePhase::Render | ScopePhase::Layout)
            ),
            "retained component state cannot be updated during render or layout"
        );
        let (_scope, _) = scope::enter_runtime(self, window, cx, ScopePhase::Event, None);
        self.flush_component_state_releases();
        let result = self
            .component_states
            .try_borrow_mut()
            .map_err(|_| anyhow!("retained component state is already borrowed"))?
            .with_mut(handle, kind, |state| body(state, window, cx));
        self.flush_component_state_releases();
        result
    }

    pub(in crate::quickjs) fn release_component_states(
        &self,
        application: &Rc<ApplicationGeneration>,
    ) {
        self.pending_component_state_releases
            .borrow_mut()
            .push(application.clone());
        self.flush_component_state_releases();
    }

    pub(in crate::quickjs) fn flush_component_state_releases(&self) {
        loop {
            let pending = std::mem::take(&mut *self.pending_component_state_releases.borrow_mut());
            if pending.is_empty() {
                return;
            }
            let Ok(mut states) = self.component_states.try_borrow_mut() else {
                self.pending_component_state_releases
                    .borrow_mut()
                    .extend(pending);
                return;
            };
            for application in pending {
                states.release_application(&application);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn retained_component_state_count(&self) -> usize {
        self.component_states
            .try_borrow()
            .map_or(0, |states| states.len())
    }
}
