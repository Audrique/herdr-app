use crate::{Tab, layout::Node};

const HISTORY: usize = 32;

impl Tab {
    pub(super) fn focus(&mut self, pane: &str) {
        if self.focused.as_deref() == Some(pane) {
            return;
        }
        if let Some(old) = self.focused.replace(pane.to_owned()) {
            self.before.retain(|p| *p != old && p != pane);
            self.before.push(old);
            if self.before.len() > HISTORY {
                self.before.remove(0);
            }
        }
    }

    pub fn focused_node(&self) -> Option<&Node> {
        self.focused
            .as_deref()
            .and_then(|id| self.root.find_pane(id))
            .or_else(|| self.root.find_by(Node::is_pane))
    }

    pub fn focused_pane(&self) -> Option<&str> {
        self.focused_node().map(|n| n.id.as_str())
    }

    pub fn is_zoomed(&self) -> bool {
        self.zoomed
    }

    pub fn zoomed_pane(&self) -> Option<&str> {
        self.zoomed.then(|| self.focused_pane()).flatten()
    }

    pub fn shown(&self) -> &Node {
        if self.zoomed
            && let Some(n) = self.focused_node()
        {
            n
        } else {
            &self.root
        }
    }

    fn has_other_pane(&self, id: &str) -> bool {
        self.root.find_by(|n| n.is_pane() && n.id != id).is_some()
    }

    /// Zoom follows keyboard focus, including when focus changes while zoomed.
    pub fn toggle_zoom(&mut self, id: &str) -> bool {
        if self.root.find_pane(id).is_none() {
            return false;
        }
        self.zoomed = self.zoomed_pane() != Some(id) && self.has_other_pane(id);
        if self.zoomed {
            self.focus(id);
        }
        self.zoomed
    }

    fn restore_history(&mut self, history: &[String]) {
        self.before.clear();
        // Keep the most recent occurrence of each surviving pane after a layout change.
        for id in history.iter().rev() {
            if self.focused.as_ref() != Some(id)
                && self.root.find_pane(id).is_some()
                && !self.before.contains(id)
            {
                self.before.push(id.clone());
                if self.before.len() == HISTORY {
                    break;
                }
            }
        }
        self.before.reverse();
    }

    pub(crate) fn restore_focus(
        &mut self,
        focused: Option<&str>,
        zoomed: Option<&str>,
        history: &[String],
    ) {
        let valid = focused.and_then(|id| self.root.find_pane(id));
        self.zoomed = valid.is_some_and(|n| zoomed == Some(&n.id) && self.has_other_pane(&n.id));
        self.focused = valid
            .or_else(|| self.root.find_by(Node::is_pane))
            .map(|n| n.id.clone());
        self.restore_history(history);
    }

    /// Undo keeps navigation that happened after the edit if its target survives.
    pub fn keep_focus_from(&mut self, current: &Tab) {
        if let Some(id) = current.focused_pane()
            && self.root.find_pane(id).is_some()
        {
            self.focused = Some(id.to_owned());
            self.restore_history(&current.before);
        }
    }

    pub(super) fn after_close(&mut self, id: &str) {
        self.before.retain(|p| p != id);
        if self.focused.as_deref() == Some(id) {
            self.zoomed = false;
            self.focused = self
                .before
                .pop()
                .or_else(|| self.root.find_by(Node::is_pane).map(|p| p.id.clone()));
        } else if self.zoomed {
            self.zoomed = self
                .focused
                .as_deref()
                .is_some_and(|p| self.has_other_pane(p));
        }
    }
}
