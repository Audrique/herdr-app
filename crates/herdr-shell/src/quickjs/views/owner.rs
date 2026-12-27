//! A mod copy keeps its policy across reloads. A callback or edit also
//! needs the exact application generation that created it.
use crate::{
    Policy,
    runtime::{ApplicationGeneration, scope},
};
use std::rc::Rc;

#[derive(Clone)]
pub(super) struct Owner {
    pub(super) application: Option<Rc<ApplicationGeneration>>,
    pub(super) policy: Rc<Policy>,
}

impl Owner {
    pub(super) fn current() -> Option<Self> {
        Some(Self {
            application: scope::current_application_generation(),
            policy: scope::current_policy()?,
        })
    }

    pub(super) fn same_as(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.policy, &other.policy)
            && match (&self.application, &other.application) {
                (Some(left), Some(right)) => Rc::ptr_eq(left, right),
                (None, None) => true,
                _ => false,
            }
    }

    pub(super) fn is_current(&self) -> bool {
        self.application.as_ref().is_none_or(|app| app.is_active())
            && Self::current().is_some_and(|owner| self.same_as(&owner))
    }
}
