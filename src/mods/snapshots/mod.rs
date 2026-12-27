//! The window publishes state here. Each loaded copy subscribes to what it reads.
use super::{Request, from_host, request, shared_store, to_host};
use crate::layout::Node;
use herdr_shell::{HostModule, HostValue};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

mod panes;
pub use panes::{
    panes_scrolled, publish_pane_program_background, publish_program_backgrounds, track_pane_view,
    untrack_pane_view,
};

#[cfg(test)]
mod tests;

thread_local! {
    static SNAPSHOT: RefCell<Snapshot> = RefCell::new(Snapshot::default());
    static LIVE_READS: RefCell<HashMap<u64, Weak<RefCell<LiveReads>>>> = RefCell::new(HashMap::new());
    static REVISIONS: RefCell<HashMap<String, u64>> = RefCell::new(HashMap::new());
}

/// Sets a value every mod can read (persisted in shared.json); the copies that read it re-render.
pub fn set_shared(key: String, value: Value) {
    let read_key = shared_key(&key);
    if shared_store::set(key, value) {
        bump_revision(&read_key);
        request(Request::Changed);
    }
}

fn shared_key(key: &str) -> String {
    format!("shared\u{0}{key}")
}

struct Snapshot {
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

fn publish(key: &'static str, set: impl FnOnce(&mut Snapshot) -> bool) -> bool {
    let changed = SNAPSHOT.with_borrow_mut(set);
    if changed {
        bump_revision(key);
    }
    changed
}

/// Something mods read changed: the copies that read it redraw.
fn bump_revision(key: &str) {
    REVISIONS.with_borrow_mut(|r| match r.get_mut(key) {
        Some(n) => *n += 1,
        None => {
            r.insert(key.to_owned(), 1);
        }
    });
}

pub fn publish_layout(layout: &Node) -> bool {
    let v = serde_json::to_value(layout).unwrap_or(Value::Null);
    fn keys(layout: &Value) -> impl Iterator<Item = &String> {
        layout
            .get("options")
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(|options| options.keys())
    }
    publish("layout", |snapshot| {
        let old = std::mem::replace(&mut snapshot.layout, v);
        // Object equality ignores option order seen by mods.
        old != snapshot.layout || keys(&old).ne(keys(&snapshot.layout))
    })
}

pub fn publish_layout_options(value: Value) -> bool {
    publish("layoutOptions", |s| replace(&mut s.layout_options, value))
}

pub fn publish_machines(value: Value) -> bool {
    publish("machines", |s| replace(&mut s.machines, value))
}

pub fn publish_spaces(value: Value) -> bool {
    publish("spaces", |s| replace(&mut s.spaces, value))
}

pub fn publish_agents(value: Value) -> bool {
    publish("agents", |s| replace(&mut s.agents, value))
}

pub fn publish_panes(value: Value) -> bool {
    publish("panes", |s| replace(&mut s.panes, value))
}

pub fn publish_floats(value: Value) -> bool {
    publish("floats", |s| replace(&mut s.floats, value))
}

pub fn publish_window(value: Value) -> bool {
    publish("window", |s| replace(&mut s.window, value))
}

pub fn publish_terminals(mut terminals: Value) -> bool {
    publish("terminals", |s| {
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

pub fn publish_selection(address: &str, selection: Value) -> bool {
    publish("terminals", |s| {
        s.terminals
            .as_array_mut()
            .and_then(|list| list.iter_mut().find(|t| t["address"] == address))
            .is_some_and(|t| replace(&mut t["selection"], selection))
    })
}

pub fn publish_focused_selection(selection: Value) -> bool {
    publish("focused", |s| {
        s.focused.is_object() && replace(&mut s.focused["selection"], selection)
    })
}

pub fn publish_focused(mut focus: Value) -> bool {
    publish("focused", |s| {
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

pub fn terminal_address(word: &str, source: &str) -> Option<String> {
    SNAPSHOT.with_borrow(|s| {
        let live = s.terminals.as_array()?;
        crate::terminal::links::terminal_address(
            word,
            source,
            live.iter().filter_map(|t| t["address"].as_str()),
        )
    })
}

#[derive(Default)]
struct LiveReads(HashMap<String, u64>);

impl LiveReads {
    fn record(&mut self, key: &str, revisions: &HashMap<String, u64>) {
        if !self.0.contains_key(key) {
            self.0
                .insert(key.to_owned(), revisions.get(key).copied().unwrap_or(0));
        }
    }

    fn changed(&mut self, revisions: &HashMap<String, u64>) -> bool {
        let mut changed = false;
        for (key, seen) in &mut self.0 {
            let revision = revisions.get(key.as_str()).copied().unwrap_or(0);
            changed |= *seen != revision;
            *seen = revision;
        }
        changed
    }
}

fn record(reads: &RefCell<LiveReads>, key: &str) {
    REVISIONS.with_borrow(|r| reads.borrow_mut().record(key, r));
}

fn read(
    reads: &RefCell<LiveReads>,
    key: &'static str,
    f: impl FnOnce(&Snapshot) -> &Value,
) -> HostValue {
    record(reads, key);
    SNAPSHOT.with_borrow(|snapshot| to_host(f(snapshot)))
}

fn reader(
    reads: Rc<RefCell<LiveReads>>,
    key: &'static str,
    f: fn(&Snapshot) -> &Value,
) -> impl Fn(&herdr_shell::HostArguments) -> herdr_shell::HostResult {
    move |_| Ok(read(&reads, key, f))
}

/// Reads in callbacks and child views count too: keep their dependencies until the copy unloads.
pub fn snapshot_changed(copy: u64) -> bool {
    LIVE_READS.with_borrow(|copies| {
        copies
            .get(&copy)
            .and_then(Weak::upgrade)
            .is_some_and(|reads| REVISIONS.with_borrow(|r| reads.borrow_mut().changed(r)))
    })
}

pub(super) fn bind(module: HostModule, copy: Option<u64>, props: &Value) -> HostModule {
    let reads = Rc::new(RefCell::new(LiveReads::default()));
    if let Some(copy) = copy {
        LIVE_READS.with_borrow_mut(|copies| {
            copies.retain(|_, reads| reads.strong_count() > 0);
            copies.insert(copy, Rc::downgrade(&reads));
        });
    }
    module
        .function("spaces", reader(reads.clone(), "spaces", |s| &s.spaces))
        .function(
            "machines",
            reader(reads.clone(), "machines", |s| &s.machines),
        )
        .function("agents", reader(reads.clone(), "agents", |s| &s.agents))
        .function("panes", {
            let reads = reads.clone();
            move |_| {
                record(&reads, "panes");
                Ok(SNAPSHOT.with_borrow(panes::describe))
            }
        })
        .function(
            "terminals",
            reader(reads.clone(), "terminals", |s| &s.terminals),
        )
        .function("terminalRows", panes::terminal_rows)
        .function("focused", reader(reads.clone(), "focused", |s| &s.focused))
        .function("layout", reader(reads.clone(), "layout", |s| &s.layout))
        .function(
            "layoutOptions",
            reader(reads.clone(), "layoutOptions", |s| &s.layout_options),
        )
        .function("window", reader(reads.clone(), "window", |s| &s.window))
        .function("placement", {
            let float = props
                .get("float")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let reads = reads.clone();
            move |_| {
                Ok(float.as_ref().map_or(HostValue::Null, |id| {
                    read(&reads, "floats", |s| {
                        s.floats.get(id).unwrap_or(&Value::Null)
                    })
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
            record(&reads, &shared_key(k));
            Ok(shared_store::read(k, to_host).unwrap_or(HostValue::Null))
        })
        .function("setShared", |a| {
            set_shared(a.string(0)?.to_owned(), from_host(a.value(1)?));
            Ok(HostValue::Null)
        })
}
