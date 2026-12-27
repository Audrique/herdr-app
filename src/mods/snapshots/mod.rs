//! The window publishes state here. Each loaded copy subscribes to what it reads.
use super::{shared_store, to_host};
use crate::layout::Node;
use herdr_shell::{HostModule, HostValue};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

mod panes;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct Snapshots {
    value: RefCell<Snapshot>,
    revisions: RefCell<HashMap<String, u64>>,
}

fn shared_key(key: &str) -> String {
    format!("shared\u{0}{key}")
}

struct Snapshot {
    views: HashMap<String, gpui::WeakEntity<crate::terminal::TerminalView>>,
    layout: Value,
    layout_options: Value,
    spaces: Value,
    machines: Value,
    agents: Value,
    /// Every pane: { pane, terminal, tab, title, cwd, branch, status, app, focused, zoomed }.
    panes: Value,
    program_backgrounds: HashMap<String, crate::terminal::vt::Rgb>,
    terminals: Value,
    focused: Value,
    /// Floating blocks by id: { edge, align, vertical }.
    floats: Value,
    /// { platform, titlebar, buttons, maximized, fullscreen, active, visible }.
    window: Value,
}

impl Default for Snapshot {
    /// Lists start empty, never null, so mods can map over them right away.
    fn default() -> Self {
        Snapshot {
            views: HashMap::new(),
            layout: Value::Null,
            layout_options: json!({}),
            spaces: json!([]),
            machines: json!([]),
            agents: json!([]),
            panes: json!([]),
            program_backgrounds: HashMap::new(),
            terminals: json!([]),
            focused: Value::Null,
            floats: json!({}),
            window: Value::Null,
        }
    }
}

fn replace(slot: &mut Value, value: Value) -> bool {
    let old = std::mem::replace(slot, value);
    old != *slot
}

impl Snapshots {
    fn publish(&self, key: &'static str, set: impl FnOnce(&mut Snapshot) -> bool) -> bool {
        let changed = set(&mut self.value.borrow_mut());
        if changed {
            self.bump_revision(key);
        }
        changed
    }

    pub(super) fn shared_changed(&self, key: &str) {
        self.bump_revision(&shared_key(key));
    }

    fn bump_revision(&self, key: &str) {
        let mut revisions = self.revisions.borrow_mut();
        if let Some(revision) = revisions.get_mut(key) {
            *revision += 1;
        } else {
            revisions.insert(key.to_owned(), 1);
        }
    }

    pub fn publish_layout(&self, layout: &Node) -> bool {
        let v = serde_json::to_value(layout).unwrap_or(Value::Null);
        fn keys(layout: &Value) -> impl Iterator<Item = &String> {
            layout
                .get("options")
                .and_then(Value::as_object)
                .into_iter()
                .flat_map(|options| options.keys())
        }
        self.publish("layout", |snapshot| {
            let old = std::mem::replace(&mut snapshot.layout, v);
            // Object equality ignores option order seen by mods.
            old != snapshot.layout || keys(&old).ne(keys(&snapshot.layout))
        })
    }

    pub fn publish_layout_options(&self, value: Value) -> bool {
        self.publish("layoutOptions", |s| replace(&mut s.layout_options, value))
    }

    pub fn publish_machines(&self, value: Value) -> bool {
        self.publish("machines", |s| replace(&mut s.machines, value))
    }

    pub fn publish_spaces(&self, value: Value) -> bool {
        self.publish("spaces", |s| replace(&mut s.spaces, value))
    }

    pub fn publish_agents(&self, value: Value) -> bool {
        self.publish("agents", |s| replace(&mut s.agents, value))
    }

    pub fn publish_panes(&self, value: Value) -> bool {
        self.publish("panes", |s| replace(&mut s.panes, value))
    }

    pub fn publish_floats(&self, value: Value) -> bool {
        self.publish("floats", |s| replace(&mut s.floats, value))
    }

    pub fn publish_window(&self, value: Value) -> bool {
        self.publish("window", |s| replace(&mut s.window, value))
    }

    pub fn publish_terminals(&self, mut terminals: Value) -> bool {
        self.publish("terminals", |s| {
            let selections: HashMap<_, _> = s
                .terminals
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|t| Some((t["address"].as_str()?, &t["selection"])))
                .collect();
            for terminal in terminals.as_array_mut().into_iter().flatten() {
                terminal["selection"] = terminal["address"]
                    .as_str()
                    .and_then(|address| selections.get(address))
                    .copied()
                    .cloned()
                    .unwrap_or(Value::Null);
            }
            replace(&mut s.terminals, terminals)
        })
    }

    pub fn publish_selection(&self, address: &str, selection: Value) -> bool {
        self.publish("terminals", |s| {
            s.terminals
                .as_array_mut()
                .and_then(|list| list.iter_mut().find(|t| t["address"] == address))
                .is_some_and(|t| replace(&mut t["selection"], selection))
        })
    }

    pub fn publish_focused_selection(&self, selection: Value) -> bool {
        self.publish("focused", |s| {
            s.focused.is_object() && replace(&mut s.focused["selection"], selection)
        })
    }

    pub fn publish_focused(&self, mut focus: Value) -> bool {
        self.publish("focused", |s| {
            if focus.is_object() {
                // Focus can change before the next frame publishes the view's selection.
                let same_view = ["pane", "terminal", "shown"]
                    .iter()
                    .all(|key| focus[*key] == s.focused[*key]);
                focus["selection"] = if same_view {
                    s.focused["selection"].clone()
                } else {
                    Value::Null
                };
            }
            replace(&mut s.focused, focus)
        })
    }
}

// Reads made by callbacks and child views stay subscribed while their mount lives.
pub(super) struct Reads {
    snapshots: Rc<Snapshots>,
    seen: RefCell<HashMap<String, u64>>,
}

impl Reads {
    pub(super) fn new(snapshots: &Rc<Snapshots>) -> Rc<Self> {
        Rc::new(Self {
            snapshots: snapshots.clone(),
            seen: RefCell::default(),
        })
    }

    fn record(&self, key: &str) {
        let mut seen = self.seen.borrow_mut();
        if !seen.contains_key(key) {
            let revision = self
                .snapshots
                .revisions
                .borrow()
                .get(key)
                .copied()
                .unwrap_or(0);
            seen.insert(key.to_owned(), revision);
        }
    }

    pub(super) fn changed(&self) -> bool {
        let revisions = self.snapshots.revisions.borrow();
        let mut changed = false;
        for (key, seen) in self.seen.borrow_mut().iter_mut() {
            let revision = revisions.get(key).copied().unwrap_or(0);
            changed |= *seen != revision;
            *seen = revision;
        }
        changed
    }

    fn read(&self, key: &'static str, f: impl FnOnce(&Snapshot) -> &Value) -> HostValue {
        self.record(key);
        to_host(f(&self.snapshots.value.borrow()))
    }

    fn reader(
        self: &Rc<Self>,
        key: &'static str,
        f: fn(&Snapshot) -> &Value,
    ) -> impl Fn(&herdr_shell::HostArguments) -> herdr_shell::HostResult + use<> {
        let reads = self.clone();
        move |_| Ok(reads.read(key, f))
    }

    pub(super) fn bind(self: Rc<Self>, module: HostModule, props: &Value) -> HostModule {
        let reads = self;
        let snapshots = reads.snapshots.clone();
        module
            .function("spaces", reads.reader("spaces", |s| &s.spaces))
            .function("machines", reads.reader("machines", |s| &s.machines))
            .function("agents", reads.reader("agents", |s| &s.agents))
            .function("panes", {
                let reads = reads.clone();
                move |_| {
                    reads.record("panes");
                    Ok(panes::describe(&reads.snapshots.value.borrow()))
                }
            })
            .function("terminals", reads.reader("terminals", |s| &s.terminals))
            .function("terminalRows", move |args| {
                panes::terminal_rows(&snapshots.value.borrow(), args)
            })
            .function("focused", reads.reader("focused", |s| &s.focused))
            .function("layout", reads.reader("layout", |s| &s.layout))
            .function(
                "layoutOptions",
                reads.reader("layoutOptions", |s| &s.layout_options),
            )
            .function("window", reads.reader("window", |s| &s.window))
            .function("placement", {
                let float = props
                    .get("float")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let reads = reads.clone();
                move |_| {
                    Ok(float.as_ref().map_or(HostValue::Null, |id| {
                        reads.read("floats", |s| s.floats.get(id).unwrap_or(&Value::Null))
                    }))
                }
            })
            .function("shared", move |a| {
                let k = a.string(0)?;
                if k == "herd.enabled" {
                    return Ok(HostValue::Bool(
                        std::env::var_os("HERDR_HERD").is_some_and(|v| v == "1"),
                    ));
                }
                reads.record(&shared_key(k));
                Ok(shared_store::read(k, to_host).unwrap_or(HostValue::Null))
            })
    }
}
