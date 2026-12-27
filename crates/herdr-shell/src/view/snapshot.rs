//! Keep a view's immutable description across GPUI frames. Every snapshot
//! owns one generation of handlers. A failed replacement leaves the current
//! one usable, and an outgoing frame may retain it through event dispatch.

use std::rc::{Rc, Weak};

use crate::{
    quickjs::ShellRuntime,
    view::spec::{SpecArena, SpecId, StructureFingerprint},
};

/// One frozen description of a script view's interface.
///
/// Built by the engine and read by the native materializer; nothing mutates one
/// after it is published. A replacement is built beside it and swapped in whole,
/// so a script render that fails leaves the previous snapshot untouched.
#[derive(Clone)]
pub struct RenderSnapshot {
    inner: Rc<SnapshotInner>,
}

struct SnapshotInner {
    /// Identifies the callbacks registered while this snapshot was built.
    generation: u64,
    root: SpecId,
    arena: SpecArena,
    /// Weak so a snapshot never keeps the VM alive; a snapshot outliving its
    /// runtime has nothing to retire, and says so by failing to upgrade.
    runtime: Weak<ShellRuntime>,
}

impl RenderSnapshot {
    pub(crate) fn new(
        runtime: &Rc<ShellRuntime>,
        generation: u64,
        root: SpecId,
        arena: SpecArena,
    ) -> Self {
        Self {
            inner: Rc::new(SnapshotInner {
                generation,
                root,
                arena,
                runtime: Rc::downgrade(runtime),
            }),
        }
    }

    pub(crate) fn root(&self) -> SpecId {
        self.inner.root
    }

    pub(crate) fn arena(&self) -> &SpecArena {
        &self.inner.arena
    }

    /// The shape of this description, with its values left out.
    ///
    /// Compared against its predecessor's by [`crate::view::ScriptView`] to
    /// count how often a rebuild produced the structure it replaced. See
    /// [`StructureFingerprint`] for what that measurement is for and what it
    /// deliberately does not prove.
    pub(crate) fn structure(&self) -> StructureFingerprint {
        self.inner.arena.structure()
    }

    /// The description as text. Rendering never needs a GPU to be verified, and
    /// reading a published snapshot never needs the VM.
    pub fn debug_tree(&self) -> String {
        self.inner.arena.debug_tree(self.inner.root)
    }

    /// How many nodes the script described. Used by benchmarks to report cost
    /// per node rather than per view.
    pub fn len(&self) -> usize {
        self.inner.arena.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.arena.is_empty()
    }
}

/// Retiring on drop is what keeps callback lifetime tied to snapshot lifetime
/// rather than to a frame or to a global render counter.
impl Drop for SnapshotInner {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.retire_callbacks(self.generation);
        }
    }
}
