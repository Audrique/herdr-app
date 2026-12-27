//! Builders record one tree per snapshot. Only an unowned node can become
//! a root, a child or the value of a named slot.

mod component;
mod debug;
mod dock;
pub(crate) mod methods;
pub(crate) use dock::{DockAction, DockCommand};
use methods::{
    ChromeHook, Event, MotionMethod, MouseEvent, PathMethod, Property, Slot, StateStyle,
};
#[cfg(test)]
mod tests;

pub(crate) use component::{
    BackgroundKind, BackgroundSpec, ChildViewSpec, Component, ListLayout, ListSpec,
    ModuleComponentSpec, TextViewFormat, TextViewSpec,
};

use crate::runtime::value::Bridged;
use gpui::SharedString;
use smallvec::SmallVec;
use std::collections::HashSet;

pub(crate) type SpecId = u32;
pub(crate) type CallbackId = u64;

/// Only a live, unowned node can be returned from a render.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SpecRoot(SpecId);

impl SpecRoot {
    pub(crate) fn into_id(self) -> SpecId {
        self.0
    }
}

pub(crate) type Params = SmallVec<[Bridged; 1]>;

/// One recorded builder call.
#[derive(Clone, Debug)]
pub(crate) enum SpecOp {
    NullaryStyle(u16),
    ParamStyle(&'static crate::components::style::Parameter, Bridged),
    Property(Property, Params),
    Motion(MotionMethod, Params),
    Path(PathMethod, Params),
    Callback(Event, CallbackId),
    Mouse(MouseEvent, gpui::MouseButton, CallbackId),
    Chrome(ChromeHook, CallbackId),
    Dock(DockAction),
    // Action names come from scripts. Interning them for the process lifetime would leak on reload.
    ActionCallback(SharedString, CallbackId),
    StateStyle(StateStyle, SpecId),
    Slot(Slot, SpecId),
}

#[derive(Clone, Copy)]
enum Owner {
    Free,
    Child(SpecId),
    Slot(SpecId),
    Root,
}

pub(crate) struct SpecNode {
    component: Component,
    owner: Owner,
    ops: SmallVec<[SpecOp; 8]>,
    children: SmallVec<[SpecId; 4]>,
}

impl SpecNode {
    pub fn component(&self) -> &Component {
        &self.component
    }

    pub fn ops(&self) -> &[SpecOp] {
        &self.ops
    }

    pub fn children(&self) -> &[SpecId] {
        &self.children
    }
}

/// One visible range owns its temporary descriptions until layout finishes.
/// Keep each root with the key that the painted row will report on click.
pub(crate) struct ItemSpecs {
    pub(crate) arena: SpecArena,
    pub(crate) rows: Vec<(SpecId, String)>,
}

/// Element descriptions for one script render.
#[derive(Default)]
pub(crate) struct SpecArena {
    nodes: Vec<SpecNode>,
    /// Total virtual rows whose native size records this render owns.
    virtual_items: usize,

    // GPUI cannot mount a retained entity at two positions in one tree.
    mounted_views: HashSet<crate::runtime::entities::EntityHandle>,
}

impl SpecArena {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.nodes.clear();
        self.mounted_views.clear();
        self.virtual_items = 0;
    }

    pub(crate) fn claim_virtual_items(&mut self, count: usize, limit: usize) -> bool {
        let Some(total) = self.virtual_items.checked_add(count) else {
            return false;
        };
        if total > limit {
            return false;
        }
        self.virtual_items = total;
        true
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn push(&mut self, component: Component) -> SpecId {
        let id = self.nodes.len() as SpecId;
        self.nodes.push(SpecNode {
            component,
            owner: Owner::Free,
            ops: SmallVec::new(),
            children: SmallVec::new(),
        });
        id
    }

    pub(crate) fn push_child_view(&mut self, child: ChildViewSpec) -> Result<SpecId, SpecError> {
        self.mount(child.handle(), Component::ChildView(child))
    }

    pub(crate) fn push_dock_area(
        &mut self,
        handle: crate::runtime::entities::EntityHandle,
    ) -> Result<SpecId, SpecError> {
        self.mount(handle, Component::DockArea(handle))
    }

    fn mount(
        &mut self,
        handle: crate::runtime::entities::EntityHandle,
        component: Component,
    ) -> Result<SpecId, SpecError> {
        if !self.mounted_views.insert(handle) {
            return Err(SpecError::DuplicateChildView);
        }
        Ok(self.push(component))
    }

    pub fn node(&self, id: SpecId) -> Option<&SpecNode> {
        self.nodes.get(id as usize)
    }

    #[cfg(test)]
    pub(crate) fn nodes(&self) -> &[SpecNode] {
        &self.nodes
    }

    pub fn push_op(&mut self, id: SpecId, op: SpecOp) -> Result<(), SpecError> {
        self.check_live(id)?;
        if let SpecOp::Slot(_, child) | SpecOp::StateStyle(_, child) = op {
            self.claim(child, Owner::Slot(id))?;
        }
        self.nodes[id as usize].ops.push(op);
        Ok(())
    }

    pub fn attach(&mut self, parent: SpecId, child: SpecId) -> Result<(), SpecError> {
        self.check_live(parent)?;
        self.claim(child, Owner::Child(parent))?;
        self.nodes[parent as usize].children.push(child);
        Ok(())
    }

    pub fn take_root(&mut self, id: SpecId) -> Result<SpecRoot, SpecError> {
        self.claim(id, Owner::Root)?;
        Ok(SpecRoot(id))
    }

    fn claim(&mut self, id: SpecId, owner: Owner) -> Result<(), SpecError> {
        self.check_live(id)?;
        if matches!(self.nodes[id as usize].owner, Owner::Slot(_)) {
            return Err(SpecError::Claimed);
        }
        // Slots stay editable. Check the existing chain before linking one to its own ancestor.
        let mut ancestor = owner;
        while let Owner::Slot(parent) | Owner::Child(parent) = ancestor {
            if parent == id {
                return Err(SpecError::SelfParent);
            }
            ancestor = self.nodes[parent as usize].owner;
        }
        self.nodes[id as usize].owner = owner;
        Ok(())
    }

    fn check_live(&self, id: SpecId) -> Result<(), SpecError> {
        let node = self.node(id).ok_or(SpecError::Expired)?;
        match node.owner {
            Owner::Free | Owner::Slot(_) => Ok(()),
            Owner::Child(_) => Err(SpecError::AlreadyParented {
                component: node.component.name(),
            }),
            Owner::Root => Err(SpecError::AlreadyReturned),
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum SpecError {
    /// The node was consumed by a method that takes an element — a state
    /// style's declarations, or a named slot — so it cannot also enter the
    /// tree.
    Claimed,
    /// The node belongs to a previous render pass.
    Expired,
    /// The node was already added to a parent.
    AlreadyParented {
        component: &'static str,
    },
    /// An element was added to itself.
    SelfParent,
    AlreadyReturned,
    /// One retained entity was described at two positions in one snapshot.
    DuplicateChildView,
}

impl std::fmt::Display for SpecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SpecError::Expired => f.write_str(
                "this element belongs to a previous render pass; elements are single-use values \
                 and must be rebuilt each time render runs",
            ),
            SpecError::AlreadyParented { component } => write!(
                f,
                "element `{component}` was already added to a parent; elements are single-use values"
            ),
            SpecError::Claimed => f.write_str(
                "this element was given to a method that takes one — a state style's \
                 declarations, or a named slot such as content — and cannot also be added \
                 to the tree",
            ),
            SpecError::AlreadyReturned => {
                f.write_str("this element has already been returned by a renderer")
            }
            SpecError::SelfParent => f.write_str("an element cannot be added to itself"),
            SpecError::DuplicateChildView => f.write_str(
                "a child view handle can be mounted only once in one snapshot; create a second \
                 Entity for a second position",
            ),
        }
    }
}

impl std::error::Error for SpecError {}
