use super::{Float, Kind, Node};

impl Node {
    /// Every node, depth first (self included).
    pub fn walk(&self) -> Vec<&Node> {
        let mut nodes = Vec::new();
        self.visit(false, &mut |node| nodes.push(node));
        nodes
    }

    fn visit<'a>(&'a self, visible_only: bool, f: &mut impl FnMut(&'a Node)) {
        if visible_only && self.hidden {
            return;
        }
        f(self);
        if visible_only && matches!(self.kind, Kind::Stack { .. }) {
            if let Some(active) = self.active_child() {
                active.visit(true, f);
            }
        } else {
            for child in self.children() {
                child.visit(visible_only, f);
            }
        }
    }

    pub fn visible_nodes(&self) -> Vec<&Node> {
        let mut nodes = Vec::new();
        self.visit(true, &mut |node| nodes.push(node));
        nodes
    }

    pub(crate) fn find_by(&self, matches: impl Fn(&Node) -> bool + Copy) -> Option<&Node> {
        if matches(self) {
            return Some(self);
        }
        self.children().iter().find_map(|c| c.find_by(matches))
    }

    pub fn find(&self, id: &str) -> Option<&Node> {
        self.find_by(|n| n.id == id)
    }

    pub(crate) fn find_pane(&self, id: &str) -> Option<&Node> {
        self.find(id).filter(|n| n.is_pane())
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut Node> {
        if self.id == id {
            return Some(self);
        }
        self.children_mut()?.iter_mut().find_map(|c| c.find_mut(id))
    }

    pub fn find_float_mut(&mut self, id: &str) -> Option<&mut Float> {
        if let Some(i) = self.floating.iter().position(|f| f.id == id) {
            return self.floating.get_mut(i);
        }
        self.children_mut()?
            .iter_mut()
            .find_map(|c| c.find_float_mut(id))
    }

    /// The ids from the root down to `id` (inclusive).
    pub fn path_to(&self, id: &str) -> Option<Vec<String>> {
        if self.id == id {
            return Some(vec![self.id.clone()]);
        }
        self.children()
            .iter()
            .find_map(|c| c.path_to(id))
            .map(|mut p| {
                p.insert(0, self.id.clone());
                p
            })
    }

    pub fn parent_of(&self, id: &str) -> Option<&Node> {
        self.children().iter().find_map(|child| {
            if child.id == id {
                Some(self)
            } else {
                child.parent_of(id)
            }
        })
    }

    pub(super) fn child_slot_mut(&mut self, id: &str) -> Option<(&mut Node, usize)> {
        if let Some(index) = self.children().iter().position(|child| child.id == id) {
            return Some((self, index));
        }
        self.children_mut()?
            .iter_mut()
            .find_map(|child| child.child_slot_mut(id))
    }

    /// Terminal blocks in tree order.
    pub fn terminals(&self) -> Vec<&Node> {
        self.matching(|n| n.terminal().is_some())
    }

    /// Pane blocks in tree order.
    pub fn panes(&self) -> Vec<&Node> {
        self.matching(Node::is_pane)
    }

    fn matching(&self, matches: impl Fn(&Node) -> bool) -> Vec<&Node> {
        let mut nodes = Vec::new();
        self.visit(false, &mut |node| {
            if matches(node) {
                nodes.push(node);
            }
        });
        nodes
    }

    /// Visible blocks (hidden nodes and inactive stack children skipped).
    pub fn visible_blocks(&self) -> Vec<&Node> {
        let mut blocks = Vec::new();
        self.visit(true, &mut |node| {
            if matches!(node.kind, Kind::Block { .. }) {
                blocks.push(node);
            }
        });
        blocks
    }

    /// Follow the top-right corner through visible splits, even before first paint.
    pub fn top_right_pane(&self) -> Option<&Node> {
        if self.hidden {
            return None;
        }
        match &self.kind {
            Kind::Block { .. } => self.is_pane().then_some(self),
            Kind::Stack { .. } => self.active_child()?.top_right_pane(),
            Kind::Row { children } => children.iter().rev().find_map(Node::top_right_pane),
            Kind::Column { children } => children.iter().find_map(Node::top_right_pane),
        }
    }

    /// The visible child of a stack.
    pub fn active_child(&self) -> Option<&Node> {
        let Kind::Stack {
            children, active, ..
        } = &self.kind
        else {
            return None;
        };
        let visible = || children.iter().filter(|child| !child.hidden);
        active
            .as_deref()
            .and_then(|id| visible().find(|child| child.id == id))
            .or_else(|| visible().next())
    }
}
