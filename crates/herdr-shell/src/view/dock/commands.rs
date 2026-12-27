use gpui::{Context, Empty, IntoElement, Render, Window};
use gpui_base::dock::{DockContext, DockPlacement, TabGroupContext};
use std::{cell::RefCell, collections::HashMap};

/// Native handlers exist only for the current frame. The script paints a
/// command with an id, then the event pass resolves it against this table.
#[derive(Default)]
pub(crate) struct DockContexts {
    tab_groups: RefCell<HashMap<u64, TabGroupContext>>,
    docks: RefCell<HashMap<DockPlacement, DockContext>>,
}

impl DockContexts {
    pub(crate) fn clear(&self) {
        self.tab_groups.borrow_mut().clear();
        self.docks.borrow_mut().clear();
    }

    pub(super) fn record_tab_group(&self, group: &TabGroupContext) {
        self.tab_groups
            .borrow_mut()
            .insert(group.node().as_u64(), group.clone());
    }

    pub(super) fn record_dock(&self, dock: &DockContext) {
        self.docks
            .borrow_mut()
            .insert(dock.placement(), dock.clone());
    }

    pub(crate) fn tab_group(&self, node: u64) -> Option<TabGroupContext> {
        self.tab_groups.borrow().get(&node).cloned()
    }

    pub(crate) fn dock(&self, placement: DockPlacement) -> Option<DockContext> {
        self.docks.borrow().get(&placement).cloned()
    }
}

/// Only the edge being dragged handles the native resize gesture.
#[derive(Clone, Copy)]
pub(crate) struct ResizingDock(pub(crate) DockPlacement);

impl Render for ResizingDock {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
