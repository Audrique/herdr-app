//! Application lifetime, scoped calls and retained state shared by script and native views.
pub(crate) mod entities;
pub(crate) mod error;
pub mod metrics;
pub(crate) mod placement;
pub(crate) mod scope;
pub(crate) mod theme_tokens;
pub(crate) mod value;

use std::{cell::Cell, rc::Rc};

/// Reloads share a policy, but each successful load has its own lifetime.
/// Entry points check this token before acting on a retained callback.
pub(crate) struct ApplicationGeneration {
    id: u64,
    active: Cell<bool>,
    pub(crate) close_deadline: Cell<Option<std::time::Instant>>,
}

impl ApplicationGeneration {
    pub(crate) fn new(id: u64) -> Rc<Self> {
        Rc::new(Self {
            id,
            active: Cell::new(true),
            close_deadline: Cell::new(None),
        })
    }

    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active.get()
    }

    pub(crate) fn retire(&self) {
        tracing::trace!(
            application_generation = self.id,
            "retiring shell application generation"
        );
        self.active.set(false);
    }
}
