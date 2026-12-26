//! Per-window journal. Only layout data and label values, never process state.
use crate::model::{Model, Space, Tab, addresses};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};

const LIMIT: usize = 32;
pub const STALE: &str = "The target changed or disappeared. Reopen Recent actions.";

#[derive(Default)]
pub struct History {
    serial: u64,
    entries: VecDeque<Entry>,
}
struct Entry {
    id: u64,
    title: String,
    undo: Option<Undo>,
    status: &'static str,
}
#[derive(Clone)]
pub enum Undo {
    Layout(Box<Layout>),
    Label(Label),
    RenameSpace {
        id: String,
        machine: Option<String>,
        before: String,
        after: String,
    },
    MoveSpace {
        id: String,
        index: usize,
        after: Vec<(String, Option<String>)>,
    },
}
#[derive(Clone)]
pub struct Label {
    pub address: String,
    pub created: u64,
    pub key: &'static str,
    pub before: String,
    pub after: String,
}
impl Label {
    pub fn matches(&self, record: &Value) -> bool {
        record["state"] == "live"
            && record["created_ms"].as_u64() == Some(self.created)
            && record["labels"][self.key].as_str().unwrap_or_default() == self.after
    }
}

#[derive(Clone)]
pub struct Placement {
    pub address: String,
    pub created: Option<u64>,
    pub park: bool,
}
#[derive(Clone)]
pub struct Layout {
    pub space: String,
    pub machine: Option<String>,
    pub tab: String,
    before: Option<Tab>,
    after: Option<Tab>,
    index: usize,
    order: Option<Vec<String>>,
    active: Option<String>,
    selected_after: Option<String>,
    pub placement: Option<Placement>,
    pub warning: Option<&'static str>,
}
pub fn spaces(m: &Model) -> Vec<(String, Option<String>)> {
    m.spaces
        .iter()
        .map(|s| (s.id.clone(), s.machine.clone()))
        .collect()
}
fn order(s: &Space) -> Vec<String> {
    s.tabs.iter().map(|t| t.id.clone()).collect()
}
fn same(a: &Tab, b: &Tab) -> bool {
    a.id == b.id
        && a.name == b.name
        && a.root == b.root
        && a.settled == b.settled
        && a.zoomed == b.zoomed
        && a.rest == b.rest
}
impl Layout {
    pub fn valid(&self, m: &Model) -> bool {
        let Some(s) = m.space(&self.space) else {
            return false;
        };
        if s.machine != self.machine || self.order.as_ref().is_some_and(|ids| *ids != order(s)) {
            return false;
        }
        match (&self.after, s.tab(&self.tab)) {
            (Some(expected), Some(now)) if same(expected, now) => {}
            (None, None) if m.space_of(&self.tab).is_none() => {}
            _ => return false,
        }
        if let Some(old) = &self.before {
            for n in old.root.walk() {
                if m.space(&n.id).is_some() || m.tab_of(&n.id).is_some_and(|t| t.id != self.tab) {
                    return false;
                }
                if let Some(addr) = n.terminal()
                    && m.pane_of(addr).is_some_and(|p| p != n.id)
                {
                    return false;
                }
            }
        }
        true
    }
    pub fn restore(&self, m: &mut Model) -> Result<(), String> {
        if !self.valid(m) {
            return Err(STALE.into());
        }
        let s = m.space_mut(&self.space).unwrap();
        let current = s.tabs.iter().position(|t| t.id == self.tab);
        let removed = current.map(|i| s.tabs.remove(i));
        if let Some(mut old) = self.before.clone() {
            // Navigation after the edit isn't itself a management operation.
            if let Some(now) = removed
                && self
                    .after
                    .as_ref()
                    .is_some_and(|t| t.focused != now.focused)
                && now
                    .focused
                    .as_ref()
                    .is_some_and(|id| old.root.find(id).is_some())
            {
                old.focused = now.focused;
                old.before = now
                    .before
                    .into_iter()
                    .filter(|id| old.root.find(id).is_some())
                    .collect();
            }
            let index = if self.order.is_some() {
                self.index
            } else {
                current.unwrap()
            };
            s.tabs.insert(index, old);
        }
        if s.active == self.selected_after
            && self.active.as_ref().is_some_and(|id| s.tab(id).is_some())
        {
            s.active = self.active.clone();
        }
        Ok(())
    }
    pub fn matches_core(&self, record: &Value) -> bool {
        let Some(p) = &self.placement else {
            return false;
        };
        let expected = |id: &str| {
            if p.park {
                crate::model::local_id(id, self.machine.as_deref()).to_owned()
            } else {
                String::new()
            }
        };
        record["state"] == "live"
            && p.created.is_some()
            && record["created_ms"].as_u64() == p.created
            && record["keep"].as_bool() == Some(p.park)
            && record["labels"]["herdr.space"].as_str().unwrap_or_default() == expected(&self.space)
            && record["labels"]["herdr.tab"].as_str().unwrap_or_default() == expected(&self.tab)
    }
}
impl History {
    pub fn push(&mut self, title: String, undo: Option<Undo>) {
        self.serial += 1;
        self.entries.push_front(Entry {
            id: self.serial,
            title,
            undo,
            status: "History only",
        });
        self.entries.truncate(LIMIT);
    }
    pub fn rows(&self, available: impl Fn(&Undo) -> bool) -> Value {
        Value::Array(
            self.entries
                .iter()
                .map(|e| {
                    let enabled = e.undo.as_ref().is_some_and(&available);
                    let action = match &e.undo {
                        None => e.status,
                        Some(_) if !enabled => "Unavailable",
                        Some(Undo::Layout(l)) if l.placement.as_ref().is_some_and(|p| p.park) => {
                            "Park…"
                        }
                        Some(Undo::Layout(l)) if l.warning.is_some() => "Undo…",
                        Some(_) => "Undo",
                    };
                    json!({"id":e.id,"title":e.title,"action":action,"enabled":enabled})
                })
                .collect(),
        )
    }
    pub fn latest(&self, available: impl Fn(&Undo) -> bool) -> Option<u64> {
        self.entries
            .iter()
            .find(|e| e.undo.as_ref().is_some_and(&available))
            .map(|e| e.id)
    }
    pub fn get(&self, id: u64) -> Result<Undo, String> {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.undo.clone())
            .ok_or_else(|| STALE.into())
    }
    pub fn done(&mut self, id: u64) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            e.undo = None;
            e.status = "Undone";
        }
    }
    pub fn reset(&mut self) {
        self.entries.clear();
    }
    // New sessions are returned by address before the first live listing arrives.
    pub fn observe(&mut self, live: &HashMap<String, Value>) {
        for entry in &mut self.entries {
            if let Some(Undo::Layout(l)) = &mut entry.undo
                && let Some(p) = &mut l.placement
                && p.created.is_none()
            {
                p.created = live.get(&p.address).and_then(|r| r["created_ms"].as_u64());
            }
        }
    }
    pub fn record(
        &mut self,
        action: &str,
        old: Space,
        m: &Model,
        target: Option<&str>,
        live: &HashMap<String, Value>,
    ) {
        let Some(new) = m.space(&old.id) else {
            self.push(format!("{action} · {} (space closed)", old.id), None);
            return;
        };
        let moved = action == "tab.move";
        let changed = if moved {
            target
        } else {
            old.tabs
                .iter()
                .find(|t| new.tab(&t.id).is_none_or(|n| !same(t, n)))
                .or_else(|| new.tabs.iter().find(|t| old.tab(&t.id).is_none()))
                .map(|t| t.id.as_str())
        };
        let Some(id) = changed else { return };
        let order_changed = order(&old) != order(new);
        if moved && !order_changed {
            return;
        }
        let (before, after) = (old.tab(id), new.tab(id));
        let Some(tab) = after.or(before) else { return };
        let description = match action {
            "tab.new" => "New tab",
            "tab.close" => "Close tab",
            "tab.rename" => "Rename tab",
            "tab.move" => "Move tab",
            "tab.settle" => "Settle tab",
            "tab.unsettle" => "Unsettle tab",
            "pane.split" => "Split pane",
            "pane.close" => "Close pane",
            "pane.rename" => "Rename pane",
            "pane.swap" => "Swap panes",
            "pane.move" => "Move pane",
            "pane.zoom" => "Toggle pane zoom",
            "pane.resize" => "Resize pane",
            "terminal.open" => "New session",
            "terminal.keep" => "Place terminal",
            "terminal.park" => "Park terminal",
            _ => action,
        };
        let name = if tab.name.is_empty() { id } else { &tab.name };
        let mut title = format!("{description} · {name}");
        if action.starts_with("pane.")
            && let Some(pane) = target
        {
            let label = tab
                .root
                .find(pane)
                .and_then(|n| n.title.as_deref().or_else(|| n.terminal()))
                .unwrap_or(pane);
            title.push_str(&format!(" · {label}"));
        }
        let addrs = |t: Option<&Tab>| t.map(|t| addresses(&t.root)).unwrap_or_default();
        let (a, b) = (addrs(before), addrs(after));
        let removed = a.iter().find(|v| !b.contains(v));
        let added = b.iter().find(|v| !a.contains(v));
        if removed.is_some() && action != "terminal.park" {
            self.push(format!("{title} · ends terminals"), None);
            return;
        }
        let placement = added.or(removed).map(|address| Placement {
            address: address.clone(),
            created: live.get(address).and_then(|r| r["created_ms"].as_u64()),
            park: added.is_some(),
        });
        let warning = match &placement {
            Some(p) if p.park => Some(
                "Remove this placement and disable Core keep? The terminal stays running but can end with its parent. This does not undo work or stop the process.",
            ),
            Some(_) => {
                Some("Restore the running terminal's original placement and enable Core keep?")
            }
            None if matches!(action, "tab.new" | "pane.split") => {
                Some("Remove this mod view? Unsaved view state may be lost.")
            }
            None if matches!(action, "tab.close" | "pane.close") => {
                Some("Reopen the mod layout? Private view state cannot be restored.")
            }
            _ => None,
        };
        let title = if let Some(p) = &placement {
            format!("{title} · {}", p.address)
        } else {
            title
        };
        let layout = Layout {
            space: old.id.clone(),
            machine: old.machine.clone(),
            tab: id.to_owned(),
            before: before.cloned(),
            after: after.cloned(),
            index: old.tabs.iter().position(|t| t.id == id).unwrap_or_default(),
            order: order_changed.then(|| order(new)),
            active: old.active.clone(),
            selected_after: new.active.clone(),
            placement,
            warning,
        };
        self.push(title, Some(Undo::Layout(Box::new(layout))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Axis, Content, Node};
    fn setup() -> (Model, History) {
        let mut m = Model::default();
        m.add_space("s", "", "/", Tab::new("a", "", "p", "t1"));
        (m, History::default())
    }
    fn capture(h: &mut History, m: &mut Model, action: &str, change: impl FnOnce(&mut Model)) {
        let old = m.space("s").unwrap().clone();
        change(m);
        h.record(action, old, m, Some("a"), &HashMap::new());
    }
    fn last(h: &History) -> Box<Layout> {
        let Undo::Layout(layout) = h.get(h.serial).unwrap() else {
            panic!()
        };
        layout
    }
    #[test]
    fn bounded_newest_first_and_no_replay() {
        let (mut m, mut h) = setup();
        capture(&mut h, &mut m, "tab.rename", |_| {});
        assert_eq!(h.rows(|_| true), json!([]));
        for i in 0..=LIMIT {
            capture(&mut h, &mut m, "tab.rename", |m| {
                m.tab_mut("a").unwrap().name = i.to_string()
            });
        }
        assert_eq!(h.entries.len(), LIMIT);
        assert_eq!(h.rows(|_| true)[0]["id"], LIMIT + 1);
        assert!(h.get(1).is_err());
        h.done(h.serial);
        assert!(h.get(h.serial).is_err());
        h.reset();
        h.push("event".into(), None);
        assert_eq!(h.serial, LIMIT as u64 + 2);
    }
    #[test]
    fn undo_targets_the_recorded_tab_and_rejects_newer_edits() {
        let (mut m, mut h) = setup();
        capture(&mut h, &mut m, "tab.rename", |m| {
            m.tab_mut("a").unwrap().name = "new".into()
        });
        m.add_tab("s", Tab::new("b", "other", "q", "t2"));
        m.tab_mut("a").unwrap().name = "conflict".into();
        assert!(last(&h).restore(&mut m).is_err());
        m.tab_mut("a").unwrap().name = "new".into();
        last(&h).restore(&mut m).unwrap();
        assert_eq!(m.tab("a").unwrap().name, "");
        assert_eq!(m.active_tab().unwrap().name, "other");
        capture(&mut h, &mut m, "tab.move", |m| {
            m.move_tab("a", 2);
        });
        last(&h).restore(&mut m).unwrap();
        assert_eq!(order(m.space("s").unwrap()), ["a", "b"]);
    }
    #[test]
    fn undo_mod_close_and_creation_never_replaces_added_work() {
        let (mut m, mut h) = setup();
        let block = Node::block(
            "view",
            Content::Mod {
                name: "demo".into(),
                props: json!({"x":1}),
            },
        );
        capture(&mut h, &mut m, "tab.new", |m| {
            m.add_tab("s", Tab::with_pane("b", "demo", block));
        });
        let create = last(&h);
        assert!(create.warning.is_some());
        capture(&mut h, &mut m, "tab.close", |m| {
            m.remove_tab("b");
        });
        last(&h).restore(&mut m).unwrap();
        assert_eq!(m.tab("b").unwrap().name, "demo");
        m.split("view", Axis::Row, "q", "t2");
        assert!(create.restore(&mut m).is_err());
        assert_eq!(m.pane_of("t2").as_deref(), Some("q"));
        capture(&mut h, &mut m, "pane.close", |m| {
            m.remove_pane("q");
        });
        assert!(h.get(h.serial).is_err());
    }
    #[test]
    fn live_placement_requires_confirmation_identity_and_labels() {
        let (mut m, mut h) = setup();
        capture(&mut h, &mut m, "pane.split", |m| {
            m.split("p", Axis::Column, "q", "t2");
        });
        let mut live = json!({"state":"live","created_ms":41,"keep":true,"labels":{"herdr.space":"s","herdr.tab":"a"}});
        assert!(!last(&h).matches_core(&live));
        h.observe(&HashMap::from([("t2".into(), live.clone())]));
        let create = last(&h);
        assert!(create.warning.is_some() && create.matches_core(&live));
        live["labels"]["herdr.tab"] = json!("other");
        assert!(!create.matches_core(&live));
        capture(&mut h, &mut m, "terminal.park", |m| {
            m.remove_pane("q");
        });
        let park = last(&h);
        assert!(!park.placement.as_ref().unwrap().park);
        park.restore(&mut m).unwrap();
        assert_eq!(m.pane_of("t2").as_deref(), Some("q"));
        create.restore(&mut m).unwrap();
        assert_eq!(m.all_addresses(), ["t1"]);
    }
    #[test]
    fn agent_undo_refuses_renames_restarts_and_finished_agents() {
        let change = Label {
            address: "t".into(),
            created: 9,
            key: "name",
            before: "".into(),
            after: "dev".into(),
        };
        let mut r = json!({"created_ms":9,"state":"live","labels":{"name":"dev"}});
        assert!(change.matches(&r));
        r["labels"]["name"] = json!("other");
        assert!(!change.matches(&r));
        r["labels"]["name"] = json!("dev");
        r["created_ms"] = json!(10);
        assert!(!change.matches(&r));
        r["created_ms"] = json!(9);
        r["state"] = json!("finished");
        assert!(!change.matches(&r));
    }
}
