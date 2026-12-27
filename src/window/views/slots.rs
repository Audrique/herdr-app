//! A terminal is visible through a slot, including swaps and agent blocks.
//! A mod may stay mounted after its slot leaves the screen.
use crate::layout::{Content, HeaderContent, Kind, Node};
use crate::mods::Instance;
use crate::window::{AppWindow, SWAP, input::floats};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(in crate::window) struct Terminals {
    pub terms: Vec<(String, String)>,
    pub displayed: HashSet<String>,
}

impl Terminals {
    fn show(&mut self, slot: &str, address: &str) {
        if self.displayed.insert(slot.to_owned()) {
            self.terms.push((slot.to_owned(), address.to_owned()));
        }
    }

    fn block(&mut self, n: &Node) {
        if let Some(address) = n.terminal() {
            self.show(&n.id, address);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::window) enum Copies {
    Shown,
    Retained,
}

impl AppWindow {
    pub(in crate::window) fn visible_terminals(&self) -> Terminals {
        let mut terminals = Terminals::default();
        let mut shows_tab = false;
        for node in self.shown_chrome().visible_nodes() {
            match node.content() {
                Some(Content::Tab { .. }) => shows_tab = true,
                Some(Content::Agent { .. }) => {
                    if let Some(addr) = self.shown_agent() {
                        // An agent outside every tab needs a view of its own.
                        let pane = self.model.pane_of(&addr);
                        terminals.show(pane.as_deref().unwrap_or(&node.id), &addr);
                    }
                }
                _ => terminals.block(node),
            }
            for float in &node.floating {
                if !float.hidden
                    && let Content::Terminal { terminal } = &float.content
                {
                    terminals.show(&floats::slot(&float.id), terminal);
                }
            }
        }
        if shows_tab && let Some(tab) = self.model.active_tab() {
            for node in tab.shown().visible_blocks() {
                if let Some(address) = self.swapped.get(&node.id) {
                    terminals.show(&format!("{}{SWAP}", node.id), address);
                } else {
                    terminals.block(node);
                }
            }
        }
        for overlay in &self.overlays {
            if let Some(root) = &overlay.layout {
                for node in root.visible_blocks() {
                    terminals.block(node);
                }
            }
        }
        terminals
    }

    pub(in crate::window) fn visible_addresses(&self) -> HashSet<String> {
        self.visible_terminals()
            .terms
            .into_iter()
            .map(|(_, addr)| addr)
            .collect()
    }

    pub(in crate::window) fn mod_slots(&self, scope: Copies) -> HashMap<String, Instance> {
        let mut slots = HashMap::new();
        let nodes = match scope {
            Copies::Shown => self.shown_chrome().visible_nodes(),
            Copies::Retained => self.chrome.walk(),
        };
        let mut shows_tab = false;
        for node in &nodes {
            add_block(&mut slots, node);
            shows_tab |= matches!(node.content(), Some(Content::Tab { .. }));
            if let Kind::Stack {
                header: Some(header),
                ..
            } = &node.kind
                && let HeaderContent::Mod { name, props } = &header.content
            {
                slots.insert(
                    format!("{}#header", node.id),
                    Instance {
                        name: name.clone(),
                        props: props.clone(),
                    },
                );
            }
            for float in &node.floating {
                if (scope == Copies::Retained || !float.hidden)
                    && let Content::Mod { name, props } = &float.content
                {
                    let (slot, inst) = float_mod(&float.id, name, props);
                    slots.insert(slot, inst);
                }
            }
        }

        let header = match scope {
            Copies::Shown => self
                .pane_frame()
                .and_then(|frame| frame.style.header.as_ref()),
            Copies::Retained => nodes
                .iter()
                .find_map(|node| node.tab_frame()?.header.as_ref()),
        };
        let mut add_pane = |node: &Node| {
            if node.is_pane()
                && let Some(HeaderContent::Mod { name, props }) = header.map(|h| &h.content)
            {
                let (slot, inst) = pane_header_mod(node, name, props);
                slots.insert(slot, inst);
            }
            add_block(&mut slots, node);
        };
        match scope {
            Copies::Shown => {
                if shows_tab && let Some(tab) = self.model.active_tab() {
                    for node in tab.shown().visible_blocks() {
                        add_pane(node);
                    }
                }
            }
            Copies::Retained => {
                for tab in self.model.tabs() {
                    for node in tab.root.walk() {
                        add_pane(node);
                    }
                }
            }
        }

        for overlay in &self.overlays {
            if let Some(copy) = self.copies.get(&overlay.slot) {
                slots.insert(overlay.slot.clone(), copy.inst.clone());
            }
            if let Some(root) = &overlay.layout {
                for node in root.visible_blocks() {
                    add_block(&mut slots, node);
                }
            }
        }
        slots
    }
}

fn add_block(slots: &mut HashMap<String, Instance>, node: &Node) {
    if let Some(Content::Mod { name, props }) = node.content() {
        slots.insert(
            node.id.clone(),
            Instance {
                name: name.clone(),
                props: props.clone(),
            },
        );
    }
}

fn float_mod(id: &str, name: &str, props: &Value) -> (String, Instance) {
    let mut props = if props.is_object() {
        props.clone()
    } else {
        json!({})
    };
    props["float"] = json!(id);
    (
        floats::slot(id),
        Instance {
            name: name.to_owned(),
            props,
        },
    )
}

fn pane_header_mod(n: &Node, name: &str, props: &Value) -> (String, Instance) {
    let mut props = if props.is_object() {
        props.clone()
    } else {
        json!({})
    };
    props["pane"] = json!(n.id);
    props["terminal"] = json!(n.terminal());
    (
        format!("{}#frame", n.id),
        Instance {
            name: name.to_owned(),
            props,
        },
    )
}
