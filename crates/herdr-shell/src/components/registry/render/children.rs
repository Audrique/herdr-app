use super::{ChildLane, MaterializeRequest};
use gpui::AnyElement;
use std::marker::PhantomData;
use std::rc::{Rc, Weak};

/// One child description owned by a single [`MaterializeRequest`].
///
/// The token is deliberately opaque. It can only be consumed by the request
/// that issued it, and only registered component identities are exposed.
pub struct ComponentChild<'request> {
    runtime: Weak<crate::ShellRuntime>,
    request_id: u64,
    pending: Option<u32>,
    component_name: Option<&'static str>,
    request_lifetime: PhantomData<&'request ()>,
}

impl ComponentChild<'_> {
    pub fn component_name(&self) -> Option<&'static str> {
        self.component_name
    }
}

impl<'a> MaterializeRequest<'a> {
    pub fn children_len(&self) -> usize {
        self.children.len() + self.remaining_child_specs() + self.issued_children
    }

    fn remaining_child_specs(&self) -> usize {
        self.child_specs.len() - self.resolved_child_specs
    }

    pub fn take_children(&mut self) -> anyhow::Result<Vec<AnyElement>> {
        anyhow::ensure!(
            self.child_lane != ChildLane::Typed,
            "{} already issued typed children; take_children is exclusive with take_typed_children",
            self.component_name
        );
        self.child_lane = ChildLane::Ordinary;
        let mut children = std::mem::take(&mut self.children).into_vec();
        while self.resolved_child_specs < self.child_specs.len() {
            let (id, _) = self.child_specs[self.resolved_child_specs];
            // Resolved before the cursor advances: a child that fails stays
            // unconsumed, so `Drop` still reports it.
            let child =
                (self.resolve_element)(id, self.window.as_deref_mut(), self.cx.as_deref_mut())?;
            self.resolved_child_specs += 1;
            children.push(child);
        }
        self.child_specs.clear();
        self.resolved_child_specs = 0;
        Ok(children)
    }

    /// An adapter must choose either typed or ordinary children for the whole request.
    pub fn take_typed_children(&mut self) -> anyhow::Result<Vec<ComponentChild<'a>>> {
        anyhow::ensure!(
            self.child_lane != ChildLane::Ordinary,
            "{} already materialized ordinary children; take_typed_children is exclusive with take_children",
            self.component_name
        );
        self.child_lane = ChildLane::Typed;
        self.resolved_child_specs = 0;
        Ok(std::mem::take(&mut self.child_specs)
            .into_iter()
            .map(|(id, component_name)| {
                self.issued_children += 1;
                ComponentChild {
                    runtime: Rc::downgrade(self.runtime),
                    request_id: self.request_id,
                    pending: Some(id),
                    component_name,
                    request_lifetime: PhantomData,
                }
            })
            .collect())
    }

    /// Materializes one opaque child token exactly once.
    pub fn materialize_child(
        &mut self,
        child: &mut ComponentChild<'a>,
    ) -> anyhow::Result<AnyElement> {
        anyhow::ensure!(
            child.request_id == self.request_id
                && Weak::ptr_eq(&child.runtime, &Rc::downgrade(self.runtime)),
            "component child belongs to a different runtime or materialization request"
        );
        let id = child
            .pending
            .ok_or_else(|| anyhow::anyhow!("component child was already consumed"))?;
        let element =
            (self.resolve_element)(id, self.window.as_deref_mut(), self.cx.as_deref_mut())?;
        // An unsuccessful build leaves the token available for a retry.
        child.pending = None;
        self.issued_children -= 1;
        Ok(element)
    }
}
