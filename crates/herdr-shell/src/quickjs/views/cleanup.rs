use crate::quickjs::ShellRuntime;
use crate::quickjs::execution::tasks;
use crate::runtime::ApplicationGeneration;
use crate::runtime::entities::{EntityHandle, EntityStore};
#[cfg(test)]
use crate::view::spec::CallbackId;
use std::cell::RefMut;
use std::collections::BTreeMap;
use std::rc::Rc;

impl ShellRuntime {
    /// This runtime's retained state.
    ///
    /// Scoped to the runtime rather than shared, so one runtime cannot resolve
    /// another's handle — see [`crate::runtime::entities`].
    pub(crate) fn entities(&self) -> RefMut<'_, EntityStore> {
        self.entities.borrow_mut()
    }

    /// Resolves a release entirely under the store borrow, then performs all
    /// GPUI and callback/task retirement after the borrow has ended.
    pub(crate) fn release_view_handle(
        &self,
        handle: EntityHandle,
        cx: &mut impl gpui::AppContext,
    ) -> bool {
        let release = { self.entities().release_view(handle) };
        let Some(release) = release else {
            return false;
        };
        self.purge_released_view_aliases(&release);
        release.retire(cx);
        true
    }

    pub(crate) fn release_application_generation(
        &self,
        application: &Rc<ApplicationGeneration>,
        cx: &mut impl gpui::AppContext,
    ) -> BTreeMap<&'static str, usize> {
        let release = { self.entities().release_application(application) };
        self.purge_released_view_aliases(&release);
        release.retire(cx);
        let callbacks = self.cancel_application_tasks(application);
        self.retire_panels(application);
        callbacks
    }

    /// The `Drop`-path counterpart of [`Self::release_application_generation`].
    ///
    /// Application effects are deliberately left to the release subscription
    /// here: their cleanups need an `App`, and this path exists precisely for
    /// callers that have none.
    pub(crate) fn release_application_generation_without_context(
        &self,
        application: &Rc<ApplicationGeneration>,
    ) {
        let release = { self.entities().release_application(application) };
        self.purge_released_view_aliases(&release);
        release.retire_without_context();
        self.cancel_application_tasks(application);
        self.retire_panels(application);
    }

    pub(in crate::quickjs) fn rollback_retained_since(
        &self,
        entities: crate::runtime::entities::EntityCheckpoint,
        tasks: tasks::TaskCheckpoint,
        cx: &mut impl gpui::AppContext,
    ) {
        self.tasks.rollback(tasks);
        let release = { self.entities().rollback(entities) };
        self.purge_released_view_aliases(&release);
        release.retire(cx);
    }

    pub(crate) fn retire_view_callbacks(&self, entity_id: gpui::EntityId) {
        self.callbacks.borrow_mut().remove_view(entity_id);
    }

    #[cfg(test)]
    pub(crate) fn live_callbacks(&self) -> usize {
        self.callbacks.borrow().len()
    }

    #[cfg(test)]
    pub(crate) fn live_callback_ids(&self) -> Vec<CallbackId> {
        self.callbacks.borrow().ids()
    }
}
