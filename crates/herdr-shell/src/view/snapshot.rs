//! Clones share an immutable description and its handlers through GPUI event dispatch.

use super::spec::{SpecArena, SpecId, SpecRoot};
use crate::quickjs::SnapshotHandlers;
use std::rc::Rc;

#[derive(Clone)]
pub struct RenderSnapshot(Rc<Snapshot>);

struct Snapshot {
    root: SpecId,
    arena: SpecArena,
    _handlers: SnapshotHandlers,
}

impl RenderSnapshot {
    pub(crate) fn new(root: SpecRoot, arena: SpecArena, handlers: SnapshotHandlers) -> Self {
        Self(Rc::new(Snapshot {
            root: root.into_id(),
            arena,
            _handlers: handlers,
        }))
    }

    pub(crate) fn root(&self) -> SpecId {
        self.0.root
    }

    pub(crate) fn arena(&self) -> &SpecArena {
        &self.0.arena
    }

    /// The description as text. Rendering never needs a GPU to be verified, and
    /// reading a published snapshot never needs the VM.
    pub fn debug_tree(&self) -> String {
        self.0.arena.debug_tree(self.0.root)
    }

    /// How many nodes the script described. Used by benchmarks to report cost
    /// per node rather than per view.
    pub fn len(&self) -> usize {
        self.0.arena.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.arena.is_empty()
    }
}
