use super::{Axis, Divider, Edge, Kind, Node, Size};

impl Node {
    /// Dock a mod at the root. Window choices stay on the root when the axis changes.
    pub fn dock(&mut self, block: Node, edge: Edge, wrapper_id: String) {
        let axis = if edge.vertical() {
            Axis::Row
        } else {
            Axis::Column
        };
        let first = matches!(edge, Edge::Left | Edge::Top);
        if self.axis() != Some(axis) {
            let mut wrapper = Self::container(wrapper_id, axis, Vec::with_capacity(2));
            wrapper.options = self.options.take();
            wrapper.titlebar = self.titlebar.take();
            wrapper.preview = self.preview.take();
            wrapper.traffic_lights = self.traffic_lights.take();
            wrapper.window_blur = std::mem::take(&mut self.window_blur);
            wrapper.terminal_menu = self.terminal_menu.take();
            wrapper.toast = self.toast.take();
            wrapper.link_handlers = std::mem::take(&mut self.link_handlers);
            wrapper.divider = Some(Divider {
                width: 1.0,
                color: "border".into(),
                hover: None,
                active: None,
            });
            let original = std::mem::replace(self, wrapper);
            self.children_mut().unwrap().push(original);
        }
        let children = self.children_mut().unwrap();
        if first {
            children.insert(0, block)
        } else {
            children.push(block)
        }
    }

    /// Gives every node without an id one, using `fresh`.
    pub fn fill_ids(&mut self, fresh: &mut impl FnMut() -> String) {
        if self.id.is_empty() {
            self.id = fresh();
        }
        if let Some(c) = self.children_mut() {
            for n in c {
                n.fill_ids(fresh);
            }
        }
    }

    /// Removes the node `id`. A row/column left with one child is replaced by
    /// that child (which takes its slot's size); stacks are kept even empty.
    pub fn remove(&mut self, id: &str) -> Option<Node> {
        let removed = remove_inner(self, id)?;
        collapse(self);
        Some(removed)
    }

    /// Removes a composition slot without simplifying the authored layout.
    pub fn remove_slot(&mut self, id: &str) -> Option<Node> {
        let removed = remove_inner(self, id)?;
        if let Some(options) = &mut self.options {
            options.remove_targets(&removed);
        }
        Some(removed)
    }

    /// Puts `new` beside `target` along `axis` (after it). Reuses the parent
    /// if it already runs along that axis, else wraps the target.
    pub fn split(&mut self, target: &str, axis: Axis, new: Node, container_id: String) -> bool {
        if let Some((parent, index)) = self.child_slot_mut(target)
            && parent.axis() == Some(axis)
        {
            let children = parent.children_mut().unwrap();
            let half = match children[index].split_size() {
                Size::Weight { weight } => {
                    let half = Some(Size::Weight {
                        weight: weight / 2.0,
                    });
                    children[index].size = half;
                    half
                }
                Size::Px { .. } => Some(Size::Weight { weight: 0.5 }),
            };
            children.insert(index + 1, Node { size: half, ..new });
            return true;
        }

        let Some(slot) = self.find_mut(target) else {
            return false;
        };
        let mut original = std::mem::replace(
            slot,
            Node::container(container_id, axis, Vec::with_capacity(2)),
        );
        slot.size = original.size.take();
        slot.children_mut().unwrap().extend([original, new]);
        true
    }

    /// Makes `child` the visible child of `stack`.
    pub fn select(&mut self, stack: &str, child: &str) -> bool {
        if let Some(s) = self.find_mut(stack)
            && let Kind::Stack {
                children, active, ..
            } = &mut s.kind
            && children.iter().any(|c| c.id == child)
        {
            *active = Some(child.to_owned());
            return true;
        }
        false
    }

    /// Swaps two nodes' places in the tree (sizes stay with the places).
    pub fn swap(&mut self, a: &str, b: &str) -> bool {
        let (mut first, mut second) = (None, None);
        let mut pending = vec![self];
        while let Some(node) = pending.pop() {
            // Stop at either match. An ancestor and its descendant cannot trade places.
            if node.id == a {
                first = Some(node);
            } else if node.id == b {
                second = Some(node);
            } else if let Some(children) = node.children_mut() {
                pending.extend(children);
            }
            if first.is_some() && second.is_some() {
                break;
            }
        }
        let (Some(first), Some(second)) = (first, second) else {
            return false;
        };
        std::mem::swap(first, second);
        std::mem::swap(&mut first.size, &mut second.size);
        true
    }
}

fn remove_inner(root: &mut Node, id: &str) -> Option<Node> {
    let (parent, index) = root.child_slot_mut(id)?;
    let removed = parent.children_mut()?.remove(index);
    match &mut parent.kind {
        Kind::Row { children } | Kind::Column { children } => {
            // Give the share back to the pane it was split from.
            if let Size::Weight { weight: gone } = removed.split_size()
                && let Some(neighbor) = children.get_mut(index.saturating_sub(1))
                && let Size::Weight { weight } = neighbor.split_size()
            {
                neighbor.size = Some(Size::Weight {
                    weight: weight + gone,
                });
            }
        }
        Kind::Stack {
            children, active, ..
        } if active.as_deref() == Some(id) => {
            *active = children
                .get(index)
                .or(children.last())
                .map(|node| node.id.clone());
        }
        _ => {}
    }
    Some(removed)
}

fn collapse(node: &mut Node) {
    // A stack's children are tabs: they keep their identity even with one
    // pane or none (the owner decides when a tab closes).
    let in_stack = matches!(node.kind, Kind::Stack { .. });
    if let Some(c) = node.children_mut() {
        for n in c.iter_mut() {
            collapse(n);
        }
        if in_stack {
            return;
        }
        // Rows/columns emptied by removals vanish; ones left with one child give way to it.
        c.retain(|n| {
            !(matches!(n.kind, Kind::Row { .. } | Kind::Column { .. }) && n.children().is_empty())
        });
        for n in c.iter_mut() {
            if matches!(n.kind, Kind::Row { .. } | Kind::Column { .. }) && n.children().len() == 1 {
                let size = n.size;
                let mut only = n.children_mut().unwrap().remove(0);
                only.size = size;
                *n = only;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Content;

    fn term(id: &str) -> Node {
        Node::block(
            id,
            Content::Terminal {
                terminal: format!("t-{id}"),
            },
        )
    }

    #[test]
    fn splitting_a_pane_does_not_require_ids_on_its_containers() {
        let group = Node::container("", Axis::Row, vec![term("a")]);
        let mut layout = Node::container("", Axis::Row, vec![group, term("b")]);
        assert_eq!(layout.parent_of("a").unwrap().children(), &[term("a")]);

        assert!(layout.split("a", Axis::Row, term("c"), "unused".into()));
        assert_eq!(layout.children().len(), 2);
        let group = &layout.children()[0];
        assert_eq!(group.children()[0].id, "a");
        assert_eq!(group.children()[1].id, "c");
        assert_eq!(layout.children()[1], term("b"));
    }

    #[test]
    fn splits_reuse_a_same_axis_parent_and_wrap_otherwise() {
        let mut n = Node::new(
            "tab",
            Kind::Stack {
                children: vec![term("a")],
                active: None,
                header: None,
            },
        );
        assert!(n.split("a", Axis::Row, term("b"), "r1".into()));
        assert_eq!(n.find("r1").map(|r| r.children().len()), Some(2));
        assert!(n.split("b", Axis::Row, term("c"), "unused".into()));
        assert_eq!(n.find("r1").map(|r| r.children().len()), Some(3));
        assert!(n.split("c", Axis::Column, term("d"), "c1".into()));
        assert_eq!(
            n.find("c1").map(|c| c
                .children()
                .iter()
                .map(|x| x.id.clone())
                .collect::<Vec<_>>()),
            Some(vec!["c".into(), "d".into()])
        );
        assert_eq!(
            n.terminals()
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "c", "d"]
        );
    }

    #[test]
    fn closing_a_split_gives_its_share_back_to_the_pane_it_came_from() {
        let w = |n: &Node, id: &str| match n.find(id).and_then(|x| x.size) {
            Some(Size::Weight { weight }) => weight,
            _ => 1.0,
        };
        let mut a = term("a");
        a.size = Some(Size::Weight { weight: 0.7 });
        let mut b = term("b");
        b.size = Some(Size::Weight { weight: 0.3 });
        let mut n = Node::container("tab", Axis::Row, vec![a, b]);
        // b split the same way: c takes half of b's share; closing c gives it back.
        n.split("b", Axis::Row, term("c"), "unused".into());
        n.remove("c");
        assert_eq!((w(&n, "a"), w(&n, "b")), (0.7, 0.3));
        // Closing the first one hands its share to the next.
        n.split("a", Axis::Row, term("d"), "unused".into());
        n.remove("a");
        assert_eq!((w(&n, "d"), w(&n, "b")), (0.7, 0.3));
    }

    #[test]
    fn removing_collapses_single_children_but_keeps_stacks_and_the_root() {
        let tab = Node::new(
            "t1",
            Kind::Row {
                children: vec![term("a"), term("b")],
            },
        );
        let mut n = Node::new(
            "tabs",
            Kind::Stack {
                children: vec![tab, term("solo")],
                active: Some("solo".into()),
                header: None,
            },
        );
        n.remove("b");
        // A stack's child keeps its identity even when one pane is left.
        assert_eq!(n.children()[0].id, "t1");
        assert_eq!(n.children()[0].children().len(), 1);
        n.remove("solo");
        assert_eq!(n.active_child().map(|c| c.id.as_str()), Some("t1"));
        // Inside it, a split left with one pane gives way to it.
        n.split("a", Axis::Column, term("c"), "c1".into());
        n.remove("c");
        assert_eq!(n.find("t1").unwrap().children()[0].id, "a");
        n.remove("t1");
        assert!(matches!(n.kind, Kind::Stack { ref children, .. } if children.is_empty()));
        // The root container itself never gives way (a tab's arrangement keeps its id).
        let mut root = Node::container("ctx", Axis::Row, vec![term("x"), term("y")]);
        root.remove("y");
        assert_eq!((root.id.as_str(), root.children().len()), ("ctx", 1));
    }

    #[test]
    fn removing_a_composition_slot_keeps_authored_containers() {
        let mut panel = Node::container("panel", Axis::Column, vec![term("panel-body")]);
        panel.hidden = true;
        panel.size = Some(Size::Px { px: 368.0 });
        let mut root = Node::container(
            "work-body",
            Axis::Row,
            vec![term("coordinator"), term("main"), panel.clone()],
        );
        assert!(root.remove_slot("coordinator").is_some());
        assert!(root.find("coordinator").is_none());
        assert_eq!(root.find("panel"), Some(&panel));
        assert!(root.remove_slot("missing").is_none());
    }

    #[test]
    fn stacks_select_and_hidden_children_fall_back() {
        let mut n = Node::new(
            "s",
            Kind::Stack {
                children: vec![term("a"), term("b")],
                active: None,
                header: None,
            },
        );
        assert!(n.select("s", "b"));
        assert_eq!(
            n.visible_blocks()
                .iter()
                .map(|b| b.id.as_str())
                .collect::<Vec<_>>(),
            ["b"]
        );
        n.find_mut("b").unwrap().hidden = true;
        assert_eq!(n.active_child().map(|c| c.id.as_str()), Some("a"));
        let ids = |nodes: Vec<&Node>| nodes.into_iter().map(|n| n.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(n.walk()), ["s", "a", "b"]);
        assert_eq!(ids(n.visible_nodes()), ["s", "a"]);
        assert_eq!(ids(n.visible_blocks()), ["a"]);
        n.hidden = true;
        assert!(n.visible_nodes().is_empty());
        assert!(n.visible_blocks().is_empty());
        assert_eq!(ids(n.walk()), ["s", "a", "b"]);
    }

    #[test]
    fn swapping_keeps_sizes_with_places() {
        let mut n = Node::container("r", Axis::Row, vec![term("a"), term("b"), term("c")]);
        n.find_mut("a").unwrap().size = Some(Size::Px { px: 100.0 });
        assert!(n.swap("a", "c"));
        let ids: Vec<_> = n.children().iter().map(|c| c.id.clone()).collect();
        assert_eq!(ids, ["c", "b", "a"]);
        assert_eq!(n.children()[0].size, Some(Size::Px { px: 100.0 }));
    }

    #[test]
    fn swapping_between_branches_never_borrows_a_layout_id() {
        let marker = "\0swap-b";
        let left = Node::container("left", Axis::Column, vec![term("a")]);
        let right = Node::container("right", Axis::Column, vec![term("b")]);
        let mut layout = Node::container("root", Axis::Row, vec![term(marker), left, right]);
        let before = layout.clone();

        assert!(layout.swap("a", "b"));
        assert_eq!(layout.children()[0], term(marker));
        assert_eq!(layout.find("left").unwrap().children(), &[term("b")]);
        assert_eq!(layout.find("right").unwrap().children(), &[term("a")]);
        assert!(layout.swap("b", "a"));
        assert_eq!(layout, before);
    }

    #[test]
    fn swapping_requires_two_disjoint_subtrees() {
        let group = Node::container("group", Axis::Column, vec![term("a")]);
        let mut layout = Node::container("root", Axis::Row, vec![group, term("b")]);
        let before = layout.clone();
        for (a, b) in [("a", "a"), ("group", "a"), ("a", "root"), ("missing", "b")] {
            assert!(!layout.swap(a, b));
            assert_eq!(layout, before);
        }
        assert!(layout.swap("b", "group"));
        assert_eq!(layout.children()[0], term("b"));
        assert_eq!(layout.children()[1], before.children()[0]);
    }
}
