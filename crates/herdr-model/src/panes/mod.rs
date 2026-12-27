//! Pane commands only target terminal and mod leaves. Layout nodes can also be containers.
mod focus;
#[cfg(test)]
mod tests;

use crate::{
    Model, Space, Tab,
    layout::{Axis, Edge, Node},
    pane,
};

impl Model {
    pub fn pane_location(&self, id: &str) -> Option<(&Space, &Tab, &Node)> {
        self.locate(|root| root.find_pane(id))
    }

    pub fn terminal_location(&self, address: &str) -> Option<(&Space, &Tab, &Node)> {
        self.locate(|root| root.find_by(|n| n.terminal() == Some(address)))
    }

    fn locate(&self, find: impl Fn(&Node) -> Option<&Node>) -> Option<(&Space, &Tab, &Node)> {
        self.spaces.iter().find_map(|space| {
            space
                .tabs
                .iter()
                .find_map(|tab| find(&tab.root).map(|pane| (space, tab, pane)))
        })
    }

    fn pane_owner_mut(&mut self, id: &str) -> Option<(&mut Tab, Option<&str>)> {
        self.spaces.iter_mut().find_map(|space| {
            let machine = space.machine.as_deref();
            space
                .tabs
                .iter_mut()
                .find(|tab| tab.root.find_pane(id).is_some())
                .map(|tab| (tab, machine))
        })
    }

    pub fn rename_pane(&mut self, id: &str, name: &str) -> bool {
        let Some(pane) = self
            .spaces
            .iter_mut()
            .flat_map(|s| &mut s.tabs)
            .find_map(|tab| tab.root.find_mut(id))
            .filter(|n| n.is_pane())
        else {
            return false;
        };
        let name = name.trim();
        pane.title = (!name.is_empty()).then(|| name.to_owned());
        true
    }

    pub fn focus_pane(&mut self, id: &str) -> bool {
        let Some((tab, _)) = self.pane_owner_mut(id) else {
            return false;
        };
        tab.focus(id);
        let id = tab.id.clone();
        self.select_tab(&id)
    }

    pub fn toggle_zoom(&mut self, id: &str) -> bool {
        self.spaces
            .iter_mut()
            .flat_map(|s| &mut s.tabs)
            .find(|tab| tab.root.find(id).is_some())
            .is_some_and(|tab| tab.toggle_zoom(id))
    }

    /// Splits `target` (a pane) with a new terminal pane and focuses it.
    pub fn split(&mut self, target: &str, axis: Axis, new_pane: &str, address: &str) -> bool {
        self.split_with(target, axis, pane(new_pane, address))
    }

    pub fn split_terminal_unfocused(
        &mut self,
        target: &str,
        axis: Axis,
        new_pane: &str,
        address: &str,
    ) -> bool {
        self.insert_split(target, axis, pane(new_pane, address), false)
    }

    /// Splits a pane with any block: a terminal, or a mod (a viewer beside the shell).
    pub fn split_with(&mut self, target: &str, axis: Axis, block: Node) -> bool {
        self.insert_split(target, axis, block, true)
    }

    fn insert_split(&mut self, target: &str, axis: Axis, block: Node, focus: bool) -> bool {
        if !block.is_pane() {
            return false;
        }
        let Some((c, machine)) = self.pane_owner_mut(target) else {
            return false;
        };
        let container = crate::fresh_id("s", machine);
        let new_pane = block.id.clone();
        if !c.root.split(target, axis, block, container) {
            return false;
        }
        if focus {
            c.zoomed = false;
            c.focus(&new_pane);
        }
        true
    }

    /// Dragging focuses the moved pane. Without an edge the two panes trade places.
    pub fn move_pane(&mut self, source: &str, target: &str, edge: Option<Edge>) -> bool {
        if source == target {
            return false;
        }
        let Some((tab, machine)) = self.pane_owner_mut(source) else {
            return false;
        };
        if tab.root.find_pane(target).is_none() {
            return false;
        }
        if let Some(edge) = edge {
            let container = crate::fresh_id("s", machine);
            // Commit the removal and insertion together, even for malformed shared layouts.
            let mut root = tab.root.clone();
            let Some(mut pane) = root.remove(source) else {
                return false;
            };
            pane.size = None;
            let axis = if edge.vertical() {
                Axis::Row
            } else {
                Axis::Column
            };
            if !root.split(target, axis, pane, container)
                || (matches!(edge, Edge::Left | Edge::Top) && !root.swap(source, target))
            {
                return false;
            }
            tab.root = root;
        } else if !tab.root.swap(source, target) {
            return false;
        }
        tab.focus(source);
        true
    }

    /// The swap command preserves both focus and the sizes of the two slots.
    pub fn swap_panes(&mut self, pane: &str, target: &str) -> Result<(), String> {
        let Some((tab, _)) = self.pane_owner_mut(pane) else {
            return Err(format!("no pane {pane:?}"));
        };
        if pane == target {
            return Err("pane.swap target is the pane itself".into());
        }
        if tab.root.find_pane(target).is_some() && tab.root.swap(pane, target) {
            return Ok(());
        }
        if self.pane_location(target).is_none() {
            return Err(format!("no target pane {target:?}"));
        }
        Err(format!("pane.swap target {target:?} is in another tab"))
    }

    /// Returns whether closing the pane also closed its tab and space.
    pub fn remove_pane(&mut self, id: &str) -> (bool, bool) {
        let Some((tab, _)) = self.pane_owner_mut(id) else {
            return (false, false);
        };
        if tab.root.id != id {
            tab.root.remove(id);
            if tab.root.find_by(Node::is_pane).is_some() {
                tab.after_close(id);
                return (false, false);
            }
        }
        let tab_id = tab.id.clone();
        let (_, space_closed) = self.remove_tab(&tab_id);
        (true, space_closed)
    }
}
