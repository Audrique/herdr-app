//! Mods: folders of JavaScript under ~/.config/herdr-app/mods that agents write and
//! Herdr runs live (gpui-shell), plus the `herdr` module they import.

use crate::workspace::{DECLARATIONS, app_dir, frame_dir, home, mods_dir, os_home};
use crate::{layout::Node, links};
use gpui::App;
use herdr_shell::{
    Capabilities, ExecuteGrant, HostError, HostModule, HostObject, HostValue, NetworkGrant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::{Rc, Weak};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

mod shared_store;
pub use shared_store::{finish_shared, shared};

#[cfg(test)]
mod lifecycle_tests;
#[cfg(test)]
mod render_tests;

thread_local! {
    static CHECKING: Cell<bool> = const { Cell::new(false) };
}

/// True while `herdr-app check` loads a mod: `init()` runs there with live
/// exec and write capabilities, so mods can see it (`herdr.checking()`) and
/// those side effects warn.
fn checking() -> bool {
    CHECKING.with(|c| c.get())
}

/// The fonts on this machine (`fonts()`): read when the window opens and
/// again when the home brings new ones.
static FONTS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn note_fonts(cx: &gpui::App) {
    // Names starting with "." are the system's private UI fonts (macOS).
    let mut names: Vec<String> = cx
        .text_system()
        .all_font_names()
        .into_iter()
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    *FONTS.lock().unwrap() = names;
}

/// Where a mod would like to go the first time it appears (mod.json).
#[derive(Deserialize, Default, Clone)]
pub struct Hint {
    #[serde(default)]
    place: Option<String>,
    #[serde(default)]
    pub size: Option<f32>,
    /// `pane.go` can give it the keyboard.
    #[serde(default)]
    pub focusable: bool,
}

impl Hint {
    pub fn dock_edge(&self) -> Option<crate::layout::Edge> {
        use crate::layout::Edge;
        match self.place.as_deref() {
            Some("none") => None,
            Some("left") => Some(Edge::Left),
            Some("top") => Some(Edge::Top),
            Some("bottom") => Some(Edge::Bottom),
            _ => Some(Edge::Right),
        }
    }
}

fn parse_link_rules(
    source: &std::io::Result<String>,
    link_manifest: bool,
) -> Result<Vec<links::Rule>, String> {
    let manifest: Value = match source {
        Ok(source) => match serde_json::from_str(source) {
            Ok(manifest) => manifest,
            Err(e) if link_manifest => return Err(format!("mod.json: {e}")),
            Err(_) => return Ok(Vec::new()),
        },
        Err(e) if link_manifest && e.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("mod.json: {e}"));
        }
        Err(_) => return Ok(Vec::new()),
    };
    if link_manifest && !manifest.is_object() {
        return Err("mod.json: expected a top-level object".into());
    }
    match manifest.get("link_handlers") {
        Some(rules) => serde_json::from_value(rules.clone())
            .map_err(|e| format!("mod.json link_handlers: {e}")),
        None => Ok(Vec::new()),
    }
}

#[derive(Clone)]
pub struct Found {
    pub dir: PathBuf,
    pub hint: Hint,
    pub has_view: bool,
    pub link_rules: Rc<[links::Rule]>,
    pub stamp: SystemTime,
    pub manifest_error: Option<String>,
}

pub fn scan(previous: &BTreeMap<String, Found>) -> BTreeMap<String, Found> {
    let mut found = scan_dir(&mods_dir(), "", previous);
    found.extend(scan_dir(&frame_dir(), "frame-", previous));
    found
}

fn scan_dir(
    root: &Path,
    prefix: &str,
    previous: &BTreeMap<String, Found>,
) -> BTreeMap<String, Found> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return BTreeMap::new();
    };
    entries
        .flatten()
        .filter_map(|e| {
            let id = format!("{prefix}{}", e.file_name().to_str()?);
            if id.starts_with('.') {
                return None;
            }
            let dir = e.path();
            let has_view = dir.join("main.js").is_file();
            let has_link = dir.join("link.js").is_file();
            let manifest_path = dir.join("mod.json");
            if !has_view && !has_link && !manifest_path.is_file() {
                return None;
            }
            let source = std::fs::read_to_string(manifest_path);
            let hint = source
                .as_ref()
                .ok()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default();
            let previous_rules = previous
                .get(&id)
                .filter(|old| old.dir == dir)
                .map(|old| &old.link_rules);
            let link_manifest =
                (has_link && !has_view) || previous_rules.is_some_and(|rules| !rules.is_empty());
            let (link_rules, manifest_error) = match parse_link_rules(&source, link_manifest) {
                Ok(rules) => {
                    let error = (!rules.is_empty() && !has_link).then(|| {
                        "mod.json declares link_handlers but link.js is missing".to_owned()
                    });
                    (rules.into(), error)
                }
                Err(error) => (previous_rules.cloned().unwrap_or_default(), Some(error)),
            };
            if !has_view && !has_link && link_rules.is_empty() && manifest_error.is_none() {
                return None;
            }
            let stamp = std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|f| f.metadata().ok()?.modified().ok())
                .max()
                .unwrap_or(SystemTime::UNIX_EPOCH);
            Some((
                id,
                Found {
                    dir,
                    hint,
                    has_view,
                    link_rules,
                    stamp,
                    manifest_error,
                },
            ))
        })
        .collect()
}

/// What mods ask of the window.
pub enum Request {
    Run {
        name: String,
        args: Value,
    },
    OpenOverlay {
        id: String,
        spec: Value,
    },
    CloseOverlay {
        id: String,
    },
    /// The OS window's title; `None` restores the default.
    SetWindowTitle(Option<String>),
    /// The app icon's badge (the Dock on macOS); `None` clears it.
    SetBadge(Option<String>),
    /// A native notification a mod posts (alert.rs); the same tag replaces it.
    SystemNotify(gpui::SystemNotification),
    /// Takes down the notification with this system tag (alert.rs).
    WithdrawSystemNotification(String),
    /// Every copy re-renders.
    Refresh,
    /// Copies whose reads changed re-render (`snapshot_changed`).
    Changed,
    /// From `herdr-app do` / `herdr-app status` (control.rs); answer on `reply`.
    Control {
        cmd: Value,
        reply: std::sync::mpsc::Sender<Value>,
    },
}

static REQUESTS: OnceLock<async_channel::Sender<Request>> = OnceLock::new();

thread_local! {
    static FINAL_KILLS: RefCell<Option<(std::sync::Arc<crate::hc::Core>, std::time::Instant)>> = const { RefCell::new(None) };
}

/// The event loop stops before queued commands run at quit. Send final terminal
/// kills to the core now, bounded by the same deadline as the mod's cleanup.
pub fn final_cleanup(
    core: std::sync::Arc<crate::hc::Core>,
    deadline: std::time::Instant,
    body: impl FnOnce(),
) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            FINAL_KILLS.with_borrow_mut(|slot| {
                slot.take();
            });
        }
    }
    FINAL_KILLS.with_borrow_mut(|slot| {
        assert!(slot.is_none(), "nested final cleanup");
        *slot = Some((core, deadline));
    });
    let _reset = Reset;
    body();
}

/// Navigation order set by the mod that lists agents, with stale entries removed and new agents appended.
pub fn agent_order(available: Vec<String>) -> Vec<String> {
    AGENT_ORDER.with(|s| {
        let mut order = Vec::new();
        for addr in s.borrow().iter().chain(available.iter()) {
            if available.contains(addr) && !order.contains(addr) {
                order.push(addr.clone());
            }
        }
        order
    })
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

pub fn request_sender() -> Option<async_channel::Sender<Request>> {
    REQUESTS.get().cloned()
}

pub fn request(r: Request) {
    if let Some(tx) = REQUESTS.get() {
        let _ = tx.try_send(r);
    }
}

thread_local! {
    /// Snapshots the window publishes; mods read them synchronously and
    /// re-render when they change.
    static SNAPSHOT: RefCell<Snapshot> = RefCell::new(Snapshot::default());
    static PANE_VIEWS: RefCell<HashMap<String, gpui::WeakEntity<crate::terminal::TerminalView>>> = RefCell::new(HashMap::new());
    static AGENT_ORDER: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Where key commands for each loaded copy go: (copy, mod, sender).
    static COMMANDS: RefCell<Vec<(u64, String, async_channel::Sender<String>)>> = const { RefCell::new(Vec::new()) };
    /// The copies on screen: only they get commands (a hidden copy kept alive must
    /// not act on the person's keys).
    static SHOWN_COPIES: RefCell<std::collections::HashSet<u64>> = RefCell::new(std::collections::HashSet::new());
    static LIVE_READS: RefCell<HashMap<u64, Weak<RefCell<LiveReads>>>> = RefCell::new(HashMap::new());
    /// How often each thing mods read has changed: a snapshot key, `shared\0<key>`.
    static REVISIONS: RefCell<HashMap<String, u64>> = RefCell::new(HashMap::new());
    static COPY_SEQ: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static OVERLAY_SEQ: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub struct Snapshot {
    pub layout: Value,
    pub layout_options: Value,
    pub spaces: Value,
    pub machines: Value,
    pub agents: Value,
    /// Every pane: { pane, terminal, tab, title, cwd, branch, status, app, focused, zoomed }.
    pub panes: Value,
    program_backgrounds: HashMap<String, crate::vt::Rgb>,
    pub terminals: Value,
    pub focused: Value,
    /// Floating blocks by id: { edge, align, vertical }.
    pub floats: Value,
    /// { platform, titlebar, buttons, maximized, fullscreen, active, visible }.
    pub window: Value,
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

/// Replaces one part of the snapshot; returns whether it changed.
fn publish(key: &'static str, set: impl FnOnce(&mut Snapshot) -> (Value, Value)) -> bool {
    publish_changed(key, |snapshot| {
        let (old, new) = set(snapshot);
        old != new
    })
}

fn publish_changed(key: &'static str, set: impl FnOnce(&mut Snapshot) -> bool) -> bool {
    let changed = SNAPSHOT.with(|s| set(&mut s.borrow_mut()));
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
    publish_changed("layout", |snapshot| {
        let old = std::mem::replace(&mut snapshot.layout, v);
        // Object equality ignores option order seen by mods.
        old != snapshot.layout || keys(&old).ne(keys(&snapshot.layout))
    })
}
pub fn publish_layout_options(v: Value) -> bool {
    publish("layoutOptions", |s| {
        (std::mem::replace(&mut s.layout_options, v.clone()), v)
    })
}
pub fn publish_machines(v: Value) -> bool {
    publish("machines", |s| {
        (std::mem::replace(&mut s.machines, v.clone()), v)
    })
}
pub fn publish_spaces(v: Value) -> bool {
    publish("spaces", |s| {
        (std::mem::replace(&mut s.spaces, v.clone()), v)
    })
}
pub fn publish_agents(v: Value) -> bool {
    publish("agents", |s| {
        (std::mem::replace(&mut s.agents, v.clone()), v)
    })
}
pub fn panes_scrolled() {
    bump_revision("panes");
}

pub fn track_pane_view(pane: String, view: &gpui::Entity<crate::terminal::TerminalView>) {
    PANE_VIEWS.with_borrow_mut(|views| {
        views.insert(pane, view.downgrade());
    });
}

pub fn untrack_pane_view(pane: &str) {
    PANE_VIEWS.with_borrow_mut(|views| {
        views.remove(pane);
    });
}

pub fn publish_program_backgrounds(backgrounds: HashMap<String, crate::vt::Rgb>) -> bool {
    let changed = SNAPSHOT.with_borrow_mut(|s| {
        if s.program_backgrounds == backgrounds {
            return false;
        }
        s.program_backgrounds = backgrounds;
        true
    });
    if changed {
        bump_revision("panes");
    }
    changed
}

pub fn publish_pane_program_background(pane: &str, color: Option<crate::vt::Rgb>) -> bool {
    let changed = SNAPSHOT.with_borrow_mut(|s| {
        if s.program_backgrounds.get(pane).copied() == color {
            return false;
        }
        if let Some(color) = color {
            s.program_backgrounds.insert(pane.to_owned(), color);
        } else {
            s.program_backgrounds.remove(pane);
        }
        true
    });
    if changed {
        bump_revision("panes");
    }
    changed
}

pub fn publish_panes(v: Value) -> bool {
    publish("panes", |s| (std::mem::replace(&mut s.panes, v.clone()), v))
}
pub fn publish_terminals(mut v: Value) -> bool {
    publish("terminals", |s| {
        let selections: HashMap<_, _> = s
            .terminals
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| Some((t["address"].as_str()?, t["selection"].clone())))
            .collect();
        for terminal in v.as_array_mut().into_iter().flatten() {
            terminal["selection"] = terminal["address"]
                .as_str()
                .and_then(|address| selections.get(address))
                .cloned()
                .unwrap_or(Value::Null);
        }
        (std::mem::replace(&mut s.terminals, v.clone()), v)
    })
}
/// Only selection changes refresh readers; output and cursor motion do not.
pub fn publish_selection(address: &str, selection: Value) -> bool {
    publish("terminals", |s| {
        let old = s.terminals.clone();
        if let Some(terminal) = s
            .terminals
            .as_array_mut()
            .and_then(|list| list.iter_mut().find(|t| t["address"] == address))
        {
            terminal["selection"] = selection.clone();
        }
        (old, s.terminals.clone())
    })
}

pub fn publish_focused_selection(selection: Value) -> bool {
    publish("focused", |s| {
        let old = s.focused.clone();
        if s.focused.is_object() {
            s.focused["selection"] = selection;
        }
        (old, s.focused.clone())
    })
}

pub fn terminal_address(word: &str, source: &str) -> Option<String> {
    SNAPSHOT.with(|s| {
        let s = s.borrow();
        let live = s.terminals.as_array()?;
        crate::links::terminal_address(
            word,
            source,
            live.iter().filter_map(|t| t["address"].as_str()),
        )
    })
}

pub fn publish_floats(v: Value) -> bool {
    publish("floats", |s| {
        (std::mem::replace(&mut s.floats, v.clone()), v)
    })
}
pub fn publish_window(v: Value) -> bool {
    publish("window", |s| {
        (std::mem::replace(&mut s.window, v.clone()), v)
    })
}
pub fn publish_focused(mut v: Value) -> bool {
    publish("focused", |s| {
        if v.is_object() {
            v["selection"] = s.focused["selection"].clone();
        }
        (std::mem::replace(&mut s.focused, v.clone()), v)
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
    SNAPSHOT.with(|s| {
        let snapshot = s.borrow();
        if key != "panes" {
            return to_host(f(&snapshot));
        }
        // Output and resizing change these numbers without invalidating mods.
        let mut panes = snapshot.panes.clone();
        for pane in panes.as_array_mut().into_iter().flatten() {
            let id = pane["pane"].as_str().unwrap_or_default();
            let background = snapshot
                .program_backgrounds
                .get(id)
                .map(|&crate::vt::Rgb(r, g, b)| format!("#{r:02x}{g:02x}{b:02x}"));
            pane["program_background"] = json!(background);
        }
        herdr_shell::with_current_app(|cx| {
            PANE_VIEWS.with_borrow(|views| {
                for pane in panes.as_array_mut().into_iter().flatten() {
                    let id = pane["pane"].as_str().unwrap_or_default();
                    let view = views
                        .get(&format!("{id}#swap"))
                        .and_then(|v| v.upgrade())
                        .or_else(|| views.get(id).and_then(|v| v.upgrade()));
                    if let Some(view) = view {
                        let view = view.read(cx);
                        // A temporary replacement is not the terminal named by this pane.
                        if pane["terminal"].as_str() == Some(view.address.as_str())
                            && let Some(bounds) = view.viewport()
                        {
                            pane["viewport"] = json!({
                                "left": f32::from(bounds.left()), "top": f32::from(bounds.top()),
                                "right": f32::from(bounds.right()), "bottom": f32::from(bounds.bottom()),
                            });
                        }
                        pane["scroll"] = view
                            .scroll_metrics()
                            .map(|m| m.json())
                            .unwrap_or(Value::Null);
                    }
                }
            });
        });
        to_host(&panes)
    })
}

fn terminal_rows(args: &herdr_shell::HostArguments) -> herdr_shell::HostResult {
    let terminal = args.string(0)?;
    let from =
        u64::try_from(args.integer(1)?).map_err(|_| HostError::new("from must be nonnegative"))?;
    let count =
        u64::try_from(args.integer(2)?).map_err(|_| HostError::new("count must be nonnegative"))?;
    let rows = herdr_shell::with_current(|window, cx| {
        SNAPSHOT.with_borrow(|snapshot| {
            let own_pane = snapshot
                .panes
                .as_array()
                .into_iter()
                .flatten()
                .find(|p| p["terminal"].as_str() == Some(terminal))
                .and_then(|p| p["pane"].as_str());
            PANE_VIEWS.with_borrow(|views| {
                views
                    .iter()
                    .filter_map(|(pane, view)| {
                        let view = view.upgrade()?;
                        let view = view.read(cx);
                        (view.address == terminal).then_some((pane, view))
                    })
                    .max_by_key(|(pane, view)| {
                        (
                            view.owns_keyboard_focus(window, cx),
                            view.on_screen_this_frame(),
                            own_pane == Some(pane.as_str()),
                        )
                    })
                    .map(|(_, view)| view.text_rows(from, count))
            })
        })
    })
    .flatten();

    let Some(rows) = rows else {
        return Ok(HostValue::Null);
    };
    let rows_value = rows
        .rows
        .into_iter()
        .map(|row| {
            HostValue::Object(vec![
                (
                    "cells".into(),
                    HostValue::Array(
                        row.cells
                            .into_iter()
                            .map(|cell| {
                                HostValue::Object(vec![
                                    ("text".into(), HostValue::Str(cell.text)),
                                    ("wide".into(), HostValue::Bool(cell.wide)),
                                ])
                            })
                            .collect(),
                    ),
                ),
                ("wrapped".into(), HostValue::Bool(row.wrapped)),
            ])
        })
        .collect();
    Ok(HostValue::Object(vec![
        ("total".into(), HostValue::Number(rows.total as f64)),
        ("rows".into(), HostValue::Array(rows_value)),
    ]))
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

struct WhistleInput {
    copy: u64,
    navigation: Value,
    requests: Vec<Request>,
}
thread_local! {
    static WHISTLE_OWNER: Cell<Option<(u64, bool)>> = const { Cell::new(None) };
    static WHISTLE_INPUT: RefCell<Option<WhistleInput>> = const { RefCell::new(None) };
}

pub fn set_whistle_owner(copy: Option<u64>) {
    WHISTLE_OWNER.with(|owner| {
        if owner.get().map(|(id, _)| id) != copy {
            owner.set(copy.map(|id| (id, false)));
        }
    });
}

pub fn whistle_owner() -> Option<u64> {
    WHISTLE_OWNER.with(|owner| owner.get().map(|(id, _)| id))
}

pub fn whistle_normal() -> bool {
    WHISTLE_OWNER.with(|owner| owner.get().is_some_and(|(_, normal)| normal))
}

// Keep the anchor's commands and overlay changes in physical key order. An
// editor opened by one keystroke must own the next one, even before a paint.
// Other copies and asynchronous calls still use the ordinary request queue.
fn input_request(copy: u64, effect: Request) {
    WHISTLE_INPUT.with_borrow_mut(|input| {
        if let Some(input) = input
            && input.copy == copy
        {
            input.requests.push(effect);
        } else {
            request(effect);
        }
    });
}

pub fn whistle_input<R>(
    copy: u64,
    navigation: Value,
    dispatch: impl FnOnce() -> R,
) -> (R, Vec<Request>) {
    WHISTLE_INPUT.with_borrow_mut(|input| {
        *input = Some(WhistleInput {
            copy,
            navigation,
            requests: Vec::new(),
        })
    });
    let result = dispatch();
    let input = WHISTLE_INPUT.with_borrow_mut(Option::take).unwrap();
    (result, input.requests)
}

/// Delivers `command` to every shown copy of `mod`. Returns whether any listens.
pub fn send_command(name: &str, command: &str) -> bool {
    let shown = SHOWN_COPIES.with(|s| s.borrow().clone());
    COMMANDS.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|(_, _, tx)| !tx.is_closed());
        let mut any = false;
        for (copy, p, tx) in c.iter() {
            if p == name && shown.contains(copy) {
                any |= tx.try_send(command.to_owned()).is_ok();
            }
        }
        any
    })
}

/// Delivers `command` to one shown copy (the block given the keyboard, not
/// every copy of its mod).
pub fn send_command_to(copy: u64, command: &str) -> bool {
    if !SHOWN_COPIES.with(|s| s.borrow().contains(&copy)) {
        return false;
    }
    send_to_copy(copy, command)
}

/// A hidden utility can keep the same JS instance. Release its editor guard
/// even if this session ended because another panel replaced it.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub fn browser_closed(copy: u64) {
    send_to_copy(copy, "native-closed");
}

fn send_to_copy(copy: u64, command: &str) -> bool {
    COMMANDS.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|(_, _, tx)| !tx.is_closed());
        c.iter()
            .any(|(id, _, tx)| *id == copy && tx.try_send(command.to_owned()).is_ok())
    })
}

/// The copies on screen now (`prepare_load` numbers them).
pub fn set_shown_copies(copies: std::collections::HashSet<u64>) {
    SHOWN_COPIES.with(|s| *s.borrow_mut() = copies);
}

pub fn new_overlay_id() -> String {
    OVERLAY_SEQ.with(|s| {
        s.set(s.get() + 1);
        format!("o{}", s.get())
    })
}

/// One loaded copy of a mod: which folder, with which props.
#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    pub name: String,
    pub props: Value,
}

impl Instance {
    pub fn key(&self) -> String {
        if self.props.is_null() {
            self.name.clone()
        } else {
            format!("{}{}", self.name, self.props)
        }
    }
}

pub fn to_host(v: &Value) -> HostValue {
    match v {
        Value::Null => HostValue::Null,
        Value::Bool(b) => HostValue::Bool(*b),
        Value::Number(n) => HostValue::Number(n.as_f64().unwrap_or(0.0)),
        Value::String(s) => HostValue::Str(s.clone()),
        Value::Array(a) => HostValue::Array(a.iter().map(to_host).collect()),
        Value::Object(o) => {
            HostValue::Object(o.iter().map(|(k, v)| (k.clone(), to_host(v))).collect())
        }
    }
}

pub fn from_host(v: &HostValue) -> Value {
    match v {
        HostValue::Null => Value::Null,
        HostValue::Bool(b) => Value::Bool(*b),
        HostValue::Number(n) if n.fract() == 0.0 && n.abs() < 9e15 => Value::from(*n as i64),
        HostValue::Number(n) => serde_json::Number::from_f64(*n).map_or(Value::Null, Value::Number),
        HostValue::Str(s) => Value::String(s.clone()),
        HostValue::Array(a) => Value::Array(a.iter().map(from_host).collect()),
        HostValue::Object(o) => {
            Value::Object(o.iter().map(|(k, v)| (k.clone(), from_host(v))).collect())
        }
    }
}

fn strings(v: Option<&HostValue>) -> Vec<String> {
    v.and_then(HostValue::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn opt_str(v: Option<&HostValue>, key: &str) -> Option<String> {
    v.and_then(|o| o.get(key))
        .and_then(HostValue::as_str)
        .map(str::to_owned)
}

const EXEC_LIMIT: Duration = Duration::from_secs(30);
const EXEC_MAX: Duration = Duration::from_secs(600);
const EXEC_OUTPUT: u64 = 8 << 20;

fn exec_limit(options: Option<&HostValue>) -> Result<Duration, HostError> {
    match options.and_then(|o| o.get("timeout")) {
        // `timeout: undefined` reaches here as Null: both mean the default, as omitting it does.
        None | Some(HostValue::Null) => Ok(EXEC_LIMIT),
        Some(HostValue::Number(ms)) if ms.is_finite() && *ms > 0.0 => Ok(Duration::from_secs_f64(
            ms.min(EXEC_MAX.as_millis() as f64) / 1000.0,
        )),
        _ => Err(HostError::new(
            "timeout must be a positive number of milliseconds",
        )),
    }
}

fn wsl_host_command(args: &[String], cwd: Option<&str>) -> Result<std::process::Command, String> {
    let cwd = match cwd {
        Some(path) => crate::wsl::host_path_if_active(Path::new(path))?,
        None => os_home(),
    };
    let mut c = crate::wsl::host_command();
    c.args(args).current_dir(cwd);
    Ok(c)
}

fn exec_output(bytes: &[u8], wsl_list: bool) -> String {
    if wsl_list {
        crate::wsl::decode_output(bytes)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

pub(crate) fn run_blocking(
    command: &str,
    args: &[String],
    cwd: Option<String>,
    limit: Duration,
) -> Result<(i32, String, String), String> {
    use std::io::Read;
    let wsl_host = cfg!(windows)
        && (command.eq_ignore_ascii_case("wsl.exe") || command.eq_ignore_ascii_case("wsl"));
    // The core may have no `hc` link beside it (a Windows zip has only herdr-core.exe).
    let program = if command == "hc" {
        crate::core_bin::path()
    } else {
        PathBuf::from(command)
    };
    let mut cmd = if wsl_host {
        wsl_host_command(args, cwd.as_deref())?
    } else if crate::wsl::active().is_some() {
        let mut c = crate::wsl::command(program, cwd.as_deref());
        c.args(args);
        c
    } else {
        let mut c = crate::spawn::detached_command(program);
        c.args(args)
            .current_dir(cwd.map(PathBuf::from).unwrap_or_else(home));
        c
    };
    // Only distro listings use wsl.exe's legacy UTF-16 output. Guest programs
    // return their own bytes, including legitimate UTF-8 NULs and CRLFs.
    let wsl_list = wsl_host && args.first().is_some_and(|a| a == "--list" || a == "-l");
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run {command}: {e}"))?;
    // Bounded: a chatty command can't fill memory; the rest is drained and dropped.
    let drain = move |r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut r = r;
            let _ = (&mut r).take(EXEC_OUTPUT).read_to_end(&mut buf);
            let _ = std::io::copy(&mut r, &mut std::io::sink());
            exec_output(&buf, wsl_list)
        })
    };
    let out = drain(Box::new(child.stdout.take().unwrap()));
    let err = drain(Box::new(child.stderr.take().unwrap()));
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{command} took longer than {} s and was stopped",
                    limit.as_secs_f64()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => return Err(e.to_string()),
        }
    };
    Ok((
        status.code().unwrap_or(-1),
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default(),
    ))
}

/// Runs a program on another machine through the core's exec: its exact output.
pub fn run_remote(
    machine: &str,
    command: &str,
    args: &[String],
    cwd: Option<String>,
) -> Result<(i32, Vec<u8>, Vec<u8>), String> {
    run_remote_with_limit(machine, command, args, cwd, EXEC_LIMIT)
}

fn run_remote_with_limit(
    machine: &str,
    command: &str,
    args: &[String],
    cwd: Option<String>,
    limit: Duration,
) -> Result<(i32, Vec<u8>, Vec<u8>), String> {
    use base64::Engine;
    let mut hc_args: Vec<String> = vec![
        "exec".into(),
        "--json".into(),
        "--on".into(),
        machine.into(),
        "--timeout".into(),
        limit.as_secs_f64().to_string(),
    ];
    if let Some(c) = cwd {
        hc_args.extend(["--cwd".into(), c]);
    }
    hc_args.push("--".into());
    hc_args.push(command.into());
    hc_args.extend(args.iter().cloned());
    // Let the remote timeout end the program and deliver its result before the wrapper expires.
    let (_, out, err) = run_blocking("hc", &hc_args, None, limit + Duration::from_secs(5))?;
    let v: Value = serde_json::from_str(out.trim())
        .or_else(|_| serde_json::from_str(err.trim()))
        .map_err(|_| format!("hc exec: {}", err.trim()))?;
    if let Some(e) = v.get("error") {
        return Err(e
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("hc exec failed")
            .to_owned());
    }
    if v.get("timed_out").and_then(Value::as_bool) == Some(true) {
        return Err(format!(
            "{command} took longer than {} s on {machine} and was stopped",
            limit.as_secs_f64()
        ));
    }
    let bytes = |k: &str| {
        base64::engine::general_purpose::STANDARD
            .decode(v.get(k).and_then(Value::as_str).unwrap_or_default())
            .map_err(|e| e.to_string())
    };
    let code = v
        .get("code")
        .and_then(Value::as_i64)
        .map_or(-1, |c| c as i32);
    Ok((code, bytes("stdout")?, bytes("stderr")?))
}

/// The agents a machine can start (`knownAgents()`), asked at most once a minute.
fn known_agents(on: Option<String>, list: Vec<Value>) -> Result<Value, String> {
    type InstalledCache =
        std::collections::HashMap<Option<String>, (std::time::Instant, Vec<String>, Vec<String>)>;
    static SEEN: std::sync::Mutex<Option<InstalledCache>> = std::sync::Mutex::new(None);
    let commands: Vec<String> = list
        .iter()
        .filter_map(|a| a["run"][0].as_str().map(str::to_owned))
        .collect();
    let cached = SEEN.lock().ok().and_then(|s| {
        s.as_ref()?
            .get(&on)
            .filter(|(at, checked, _)| at.elapsed().as_secs() < 60 && checked == &commands)
            .map(|(_, _, v)| v.clone())
    });
    let have = if let Some(cached) = cached {
        cached
    } else {
        let found = crate::programs::installed(&commands, on.as_deref())?;
        if let Ok(mut s) = SEEN.lock() {
            s.get_or_insert_with(std::collections::HashMap::new).insert(
                on.clone(),
                (std::time::Instant::now(), commands, found.clone()),
            );
        }
        found
    };
    Ok(Value::Array(
        list.into_iter()
            .map(|mut a| {
                let run = a["run"][0].as_str().unwrap_or_default().to_owned();
                a["installed"] = json!(have.contains(&run));
                a
            })
            .collect(),
    ))
}

/// A text file on this machine (or inside the active WSL distribution).
fn read_local(path: &str) -> Result<Option<String>, String> {
    crate::mod_files::read(&crate::wsl::host_path_if_active(Path::new(path))?)
}

/// Only open regular files, and return at most one byte over the preview limit.
fn read_remote(machine: &str, path: &str) -> Result<Option<String>, String> {
    read_remote_with(path, |command, args| {
        run_remote(machine, command, args, None)
    })
}

fn windows_preview_path_allowed(path: &str) -> bool {
    if path.starts_with(r"\??\") {
        return false;
    }
    let Some(unc) = path.strip_prefix(r"\\") else {
        return true;
    };
    let mut parts = unc.split('\\').filter(|part| !part.is_empty());
    let dot_alias = |part: &str| part.trim_end_matches([' ', '.']).is_empty();
    let Some(server) = parts.next() else {
        return false;
    };
    let share = if matches!(server, "." | "?") {
        let Some(device) = parts.next() else {
            return false;
        };
        if device.eq_ignore_ascii_case("UNC") {
            if parts.next().is_none_or(dot_alias) {
                return false;
            }
            parts.next()
        } else {
            let file_device = matches!(device.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z', b':'])
                || device
                    .get(..7)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("Volume{"))
                    && device.ends_with('}')
                    && device[7..device.len() - 1]
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() || b == b'-');
            if !file_device {
                return false;
            }
            None
        }
    } else {
        if dot_alias(server) {
            return false;
        }
        parts.next()
    };
    if let Some(share) = share {
        let share = share.trim_end_matches([' ', '.']);
        if share.is_empty()
            || share.eq_ignore_ascii_case("pipe")
            || share.eq_ignore_ascii_case("IPC$")
        {
            return false;
        }
    }
    // MSYS can resolve .. above the share or device root before checking the file.
    let mut depth = 0;
    for part in parts {
        match part.trim_end_matches(' ') {
            "" | "." => {}
            ".." if depth == 0 => return false,
            ".." => depth -= 1,
            _ => depth += 1,
        }
    }
    true
}

fn read_remote_with(
    path: &str,
    mut run: impl FnMut(&str, &[String]) -> Result<(i32, Vec<u8>, Vec<u8>), String>,
) -> Result<Option<String>, String> {
    let max = crate::mod_files::LIMIT + 1;
    let windows_path = path.replace('/', "\\");
    let mut native = windows_path.as_str();
    while let Some((_, tail)) = native.split_once("::").filter(|(provider, _)| {
        provider.eq_ignore_ascii_case("FileSystem")
            || provider.eq_ignore_ascii_case(r"Microsoft.PowerShell.Core\FileSystem")
    }) {
        native = tail;
    }
    let windows_path_allowed = windows_preview_path_allowed(native);
    // Git's sh can expand path arguments before the script runs.
    if !windows_path_allowed {
        let probe = run("sh", &["-c".into(), r#"[ "${OS-}" != Windows_NT ]"#.into()]);
        match probe {
            Ok((0, _, _)) => {}
            Ok(_) => return Ok(None),
            Err(e) if e.starts_with("cannot start sh:") => return Ok(None),
            Err(e) => return Err(e),
        }
    }
    let script = r#"test -f "$1" || { [ "${OS-}" = Windows_NT ] && exit 127; exit 1; }
        exec head -c "$2" -- "$1""#;
    let read = run(
        "sh",
        &[
            "-c".into(),
            script.into(),
            "sh".into(),
            path.into(),
            max.to_string(),
        ],
    );
    let use_powershell = match &read {
        Ok((126 | 127, _, _)) => true,
        Err(e) => e.starts_with("cannot start sh:"),
        _ => false,
    };
    let (code, out, _) = if use_powershell {
        if !windows_path_allowed {
            return Ok(None);
        }
        let path = crate::programs::powershell_quote(native);
        let script = format!(
            r#"
            $path = {path}
            if ($path -match '^[a-z]:\\' -or $path.StartsWith('\\')) {{
                try {{ $full = [IO.Path]::GetFullPath($path) }} catch {{ exit 1 }}
                if ($full -match '^[a-z]:\\') {{ $path = '\\?\' + $full }}
                elseif ($full.StartsWith('\\') -and $full -notmatch '^\\\\[?.]\\') {{ $path = '\\?\UNC\' + $full.Substring(2) }}
            }}
            $file = Get-Item -LiteralPath $path -Force -ErrorAction SilentlyContinue
            if ($file -isnot [IO.FileInfo]) {{ exit 1 }}
            $reader = [IO.BinaryReader]::new($file.OpenRead())
            try {{ $bytes = $reader.ReadBytes({max}); [Console]::OpenStandardOutput().Write($bytes, 0, $bytes.Length) }}
            finally {{ $reader.Dispose() }}
        "#
        );
        run(
            "powershell.exe",
            &["-NoProfile".into(), "-Command".into(), script],
        )?
    } else {
        read?
    };
    if code != 0 {
        return Ok(None);
    }
    if out.len() as u64 > crate::mod_files::LIMIT {
        return Err("Text file exceeds 1 MiB".into());
    }
    Ok(Some(String::from_utf8_lossy(&out).into_owned()))
}

fn exec_future(
    command: String,
    args: Vec<String>,
    cwd: Option<String>,
    on: Option<String>,
    limit: Duration,
) -> impl std::future::Future<Output = Result<HostValue, HostError>> + Send {
    let (tx, rx) = async_channel::bounded(1);
    let run = move || {
        let r = match on {
            Some(m) => run_remote_with_limit(&m, &command, &args, cwd, limit).map(|(c, o, e)| {
                (
                    c,
                    String::from_utf8_lossy(&o).into_owned(),
                    String::from_utf8_lossy(&e).into_owned(),
                )
            }),
            None => run_blocking(&command, &args, cwd, limit),
        };
        let _ = tx.send_blocking(r);
    };
    #[cfg(not(test))]
    std::thread::spawn(run);
    // GPUI tests cannot be woken from a foreign thread. Queue the real result
    // before polling the receiver, without changing production dispatch.
    #[cfg(test)]
    run();
    async move {
        let (code, stdout, stderr) = rx
            .recv()
            .await
            .map_err(|_| HostError::new("the command was lost"))?
            .map_err(HostError::new)?;
        Ok(HostObject::new()
            .field("code", code as f64)
            .field("stdout", stdout)
            .field("stderr", stderr)
            .into())
    }
}

fn disabled_updates() -> Value {
    json!({
        "app": { "version": env!("CARGO_PKG_VERSION"), "available": null, "ready": null,
                 "updates": false, "downloading": false, "error": null },
        "notes": [],
        "core": { "version": null, "managed": null, "ready": null, "updating": false, "error": null },
        "mode": "off", "off_because": null, "checked": null, "check_failed": false,
        "checks": false, "checking": false
    })
}

fn module(inst: Instance, copy: u64) -> HostModule {
    let reads = Rc::new(RefCell::new(LiveReads::default()));
    LIVE_READS.with_borrow_mut(|copies| {
        copies.retain(|_, reads| reads.strong_count() > 0);
        copies.insert(copy, Rc::downgrade(&reads));
    });
    let props = inst.props.clone();
    let (cmd_tx, commands) = async_channel::unbounded::<String>();
    COMMANDS.with_borrow_mut(|commands| {
        commands.retain(|(_, _, tx)| !tx.is_closed());
        commands.push((copy, inst.name.clone(), cmd_tx));
    });
    let clicks = std::cell::OnceCell::new();
    let click_mod = inst.name.clone();
    let (notify_as, withdraw_as) = (inst.name.clone(), inst.name.clone());
    let module = HostModule::new("herdr")
        .async_function("exec", |a| {
            let command = a.string(0)?.to_owned();
            if checking() {
                tracing::warn!("check: mod exec'd `{command}`; the child runs for real");
            }
            Ok(exec_future(
                command,
                strings(a.get(1)),
                opt_str(a.get(2), "cwd"),
                opt_str(a.get(2), "on"),
                exec_limit(a.get(2))?,
            ))
        })
        .async_function("readTextFile", |a| {
            let path = a.string(0)?.to_owned();
            let on = opt_str(a.get(1), "on");
            let read = crate::mod_files::read_with(on, path, |on, path| match on {
                Some(m) => read_remote(m, path),
                None => read_local(path),
            });
            Ok(async move {
                let text = read
                    .recv()
                    .await
                    .map_err(|e| HostError::new(e.to_string()))?
                    .map_err(HostError::new)?;
                Ok(text.map(HostValue::from).unwrap_or(HostValue::Null))
            })
        })
        .async_function("writeTextFile", |a| {
            let expected = a.get(2).and_then(|v| match v {
                HostValue::Str(s) => Some(s.clone()),
                _ => None,
            });
            let path = a.string(0)?.to_owned();
            if checking() {
                tracing::warn!("check: mod wrote `{path}`; the write lands for real");
            }
            Ok(crate::mod_files::write_text(
                path,
                a.string(1)?.to_owned(),
                expected,
            ))
        })
        .async_function("hc", |a| {
            if checking() {
                tracing::warn!("check: mod called hc; it runs for real");
            }
            Ok(exec_future(
                "hc".into(),
                strings(a.get(0)),
                None,
                None,
                EXEC_LIMIT,
            ))
        })
        .function("checking", |_| Ok(HostValue::Bool(checking())))
        .function("home", |_| Ok(home().to_string_lossy().into_owned().into()))
        .function("appHome", |_| {
            Ok(app_dir().to_string_lossy().into_owned().into())
        })
        .function("fonts", |_| Ok(to_host(&json!(*FONTS.lock().unwrap()))))
        // Keep the published host interface usable by installed mods. Whistle
        // checks app.version. No report, updater, clipboard read or sender runs.
        .function("updates", |_| Ok(to_host(&disabled_updates())))
        .function("presentUpdateNotes", |_| Ok(HostValue::Null))
        .function("telemetry", |_| Ok(HostValue::Null))
        .function("feedbackPreview", |_| {
            Ok(to_host(&json!({ "body": null, "available": false })))
        })
        .function("feedbackPasteImage", |_| Ok(HostValue::Null))
        .function("feedbackAttachImages", |_| Ok(to_host(&json!([]))))
        .async_function("feedbackPickImages", |_| {
            Ok(async { Ok(to_host(&json!([]))) })
        })
        .function("feedbackClearImages", |_| Ok(HostValue::Null))
        .async_function("sendFeedback", |_| {
            Ok(async { Ok(HostValue::Str("Feedback is disabled".into())) })
        })
        .async_function("knownAgents", |a| {
            let on = opt_str(a.get(0), "on");
            // The table is loaded on the window thread; workers have only defaults.
            let list = crate::programs::startable();
            let (tx, rx) = async_channel::bounded(1);
            std::thread::spawn(move || {
                let _ = tx.send_blocking(known_agents(on, list));
            });
            Ok(async move {
                let agents = rx
                    .recv()
                    .await
                    .map_err(|_| HostError::new("the agent check was lost"))?
                    .map_err(HostError::new)?;
                Ok(to_host(&agents))
            })
        })
        .async_function("pickFolder", |a| {
            let prompt = a
                .get(0)
                .map(from_host)
                .and_then(|v| v.get("prompt").and_then(Value::as_str).map(str::to_owned))
                .unwrap_or_else(|| "Open".into());
            let picked = herdr_shell::with_current_app(|cx| {
                cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some(prompt.into()),
                })
            })
            .ok_or_else(|| HostError::new("no window to pick from"))?;
            Ok(async move {
                let path = picked
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .flatten()
                    .and_then(|p| p.into_iter().next());
                let Some(path) = path else {
                    return Ok(HostValue::Null);
                };
                let (tx, rx) = async_channel::bounded(1);
                std::thread::spawn(move || {
                    let _ = tx.send_blocking(crate::wsl::linux_path_if_active(&path));
                });
                let path = rx
                    .recv()
                    .await
                    .map_err(|e| HostError::new(e.to_string()))?
                    .map_err(HostError::new)?;
                Ok(HostValue::Str(path))
            })
        })
        .async_function("pickFiles", |a| {
            let options = a.get(0);
            let prompt = opt_str(options, "prompt").unwrap_or_else(|| "Open".into());
            let multiple = options
                .and_then(|o| o.get("multiple"))
                .and_then(HostValue::as_bool)
                .unwrap_or(false);
            let picked = herdr_shell::with_current_app(|cx| {
                cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple,
                    prompt: Some(prompt.into()),
                })
            })
            .ok_or_else(|| HostError::new("no window to pick from"))?;
            Ok(async move {
                let paths = picked
                    .await
                    .map_err(|_| HostError::new("the file picker was lost"))?
                    .map_err(|error| HostError::new(error.to_string()))?;
                picked_files(paths)
            })
        })
        .function("themes", |_| {
            Ok(to_host(&json!([{
                "name": crate::settings::THEME, "light": false, "colors": &*crate::settings::theme()
            }])))
        })
        .function("playSound", |a| {
            crate::sound::play(a.string(0)?);
            Ok(HostValue::Null)
        })
        .function("whistleKeybindings", move |_| {
            if whistle_owner() != Some(copy) {
                return Ok(HostValue::Null);
            }
            Ok(crate::keys::source::snapshot()
                .map(|doc| to_host(&doc))
                .unwrap_or(HostValue::Null))
        })
        .function("whistleInputMode", move |a| {
            let mode = WHISTLE_OWNER.with(|owner| {
                let (id, current) = owner.get().filter(|(id, _)| *id == copy)?;
                let normal = a.get(0).and_then(HostValue::as_bool).unwrap_or(current);
                owner.set(Some((id, normal)));
                Some(if normal { "whistle" } else { "type" })
            });
            Ok(mode.map(HostValue::from).unwrap_or(HostValue::Null))
        })
        .function("whistlePaneNavigation", move |_| {
            Ok(WHISTLE_INPUT.with_borrow(|input| {
                input
                    .as_ref()
                    .filter(|input| input.copy == copy)
                    .map(|input| to_host(&input.navigation))
                    .unwrap_or(HostValue::Null)
            }))
        })
        .function("run", move |a| {
            let name = a.string(0)?.to_owned();
            let args = a.get(1).map(from_host).unwrap_or(Value::Null);
            if let Some(command) = crate::commands::find(&name) {
                crate::commands::validate_args(command, &args).map_err(HostError::new)?;
            }
            let final_kill = (name == "terminal.kill")
                .then(|| FINAL_KILLS.with_borrow(Clone::clone))
                .flatten();
            if let Some((core, deadline)) = final_kill {
                if let Err(error) = core.call_timeout(
                    &name,
                    args,
                    deadline.saturating_duration_since(std::time::Instant::now()),
                ) {
                    tracing::warn!("final terminal.kill: {error:#}");
                }
            } else {
                input_request(copy, Request::Run { name, args });
            }
            Ok(HostValue::Null)
        })
        .function("spaces", reader(reads.clone(), "spaces", |s| &s.spaces))
        .function(
            "machines",
            reader(reads.clone(), "machines", |s| &s.machines),
        )
        .function("agents", reader(reads.clone(), "agents", |s| &s.agents))
        .function("panes", reader(reads.clone(), "panes", |s| &s.panes))
        .function("setAgentOrder", |a| {
            AGENT_ORDER.with(|s| *s.borrow_mut() = strings(a.get(0)));
            Ok(HostValue::Null)
        })
        .function("setWindowTitle", |a| {
            let title = match a.get(0) {
                Some(v) if !v.is_null() => Some(a.string(0)?.to_owned()),
                _ => None,
            };
            request(Request::SetWindowTitle(title));
            Ok(HostValue::Null)
        })
        .function("setBadge", |a| {
            let text = match a.get(0) {
                Some(v) if !v.is_null() => Some(a.string(0)?.to_owned()),
                _ => None,
            };
            request(Request::SetBadge(text));
            Ok(HostValue::Null)
        })
        .function("systemNotify", move |a| {
            let n = from_host(a.value(0)?);
            let field = |k: &str| {
                n.get(k)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            let (tag, title) = (field("tag"), field("title"));
            if tag.is_empty() || title.is_empty() {
                return Err(HostError::new("systemNotify needs { tag, title }"));
            }
            request(Request::SystemNotify(crate::alert::notification(
                &notify_as,
                &tag,
                title,
                field("body"),
            )));
            Ok(HostValue::Null)
        })
        .function("withdrawSystemNotification", move |a| {
            request(Request::WithdrawSystemNotification(
                crate::alert::system_tag(&withdraw_as, a.string(0)?),
            ));
            Ok(HostValue::Null)
        })
        .function(
            "terminals",
            reader(reads.clone(), "terminals", |s| &s.terminals),
        )
        .function("terminalRows", terminal_rows)
        .function("focused", reader(reads.clone(), "focused", |s| &s.focused))
        .function("layout", reader(reads.clone(), "layout", |s| &s.layout))
        .function(
            "layoutOptions",
            reader(reads.clone(), "layoutOptions", |s| &s.layout_options),
        )
        .function("layouts", |_| {
            Ok(to_host(&json!(crate::workspace::SHIPPED)))
        })
        .function("commands", |_| {
            let list: Vec<Value> = crate::commands::COMMANDS
                .iter()
                .map(|c| {
                    let args: Vec<Value> = c
                        .args
                        .iter()
                        .map(|a| json!({ "name": a.name, "required": a.required }))
                        .collect();
                    json!({ "name": c.name, "args": args, "about": c.about })
                })
                .collect();
            Ok(to_host(&Value::Array(list)))
        })
        .function("window", reader(reads.clone(), "window", |s| &s.window))
        .function("theme", |_| {
            Ok(to_host(
                &serde_json::to_value(&*crate::settings::theme()).unwrap_or(Value::Null),
            ))
        })
        .function("settings", |_| {
            Ok(to_host(
                &serde_json::to_value(&*crate::settings::get()).unwrap_or(Value::Null),
            ))
        })
        .function("keys", |_| {
            let list: Vec<Value> = crate::keys::listing()
                .into_iter()
                .map(|(s, k, a)| json!({ "section": s, "keys": k, "action": a }))
                .collect();
            Ok(to_host(&Value::Array(list)))
        })
        .function("openOverlay", move |a| {
            let mut spec = from_host(a.value(0)?);
            if spec.get("mod").is_none()
                && let Some(old) = spec.get("piece").cloned()
            {
                spec["mod"] = old;
            }
            if spec.get("mod").and_then(Value::as_str).is_none()
                && !spec.get("layout").is_some_and(Value::is_object)
            {
                return Err(HostError::new(
                    "openOverlay needs { mod: \"<folder>\" } or { layout: {...} }",
                ));
            }
            let id = new_overlay_id();
            input_request(
                copy,
                Request::OpenOverlay {
                    id: id.clone(),
                    spec,
                },
            );
            Ok(id.into())
        })
        .function("closeOverlay", move |a| {
            input_request(
                copy,
                Request::CloseOverlay {
                    id: a.string(0)?.to_owned(),
                },
            );
            Ok(HostValue::Null)
        })
        .function("notify", |a| {
            let id = new_overlay_id();
            let n = from_host(a.value(0)?);
            request(Request::OpenOverlay {
                id: id.clone(),
                spec: json!({ "kind": "toast", "notification": n }),
            });
            Ok(id.into())
        })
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
        .function("props", move |_| Ok(to_host(&props)))
        .function("shared", {
            let reads = reads.clone();
            move |a| {
                let k = a.string(0)?;
                if k == "herd.enabled" {
                    return Ok(HostValue::Bool(
                        std::env::var_os("HERDR_HERD").is_some_and(|v| v == "1"),
                    ));
                }
                record(&reads, &shared_key(k));
                Ok(shared_store::read(k, to_host).unwrap_or(HostValue::Null))
            }
        })
        .function("setShared", |a| {
            set_shared(a.string(0)?.to_owned(), from_host(a.value(1)?));
            Ok(HostValue::Null)
        })
        .cancellable_async_function("watchFolder", HostValue::Array(vec![]), |a| {
            let path = a.string(0)?.to_owned();
            let executor = if crate::wsl::active().is_some() {
                Some(
                    herdr_shell::with_current_app(|cx| cx.background_executor().clone())
                        .ok_or_else(|| HostError::new("no app to watch folders"))?,
                )
            } else {
                None
            };
            Ok(async move {
                let watch = crate::files::next_change(path);
                let result = match executor {
                    Some(executor) => executor.spawn(watch).await,
                    None => watch.await,
                };
                result.map(|v| to_host(&json!(v))).map_err(HostError::new)
            })
        })
        .async_function("nextCommand", move |_| {
            let rx = commands.clone();
            Ok(async move {
                rx.recv()
                    .await
                    .map(HostValue::Str)
                    .map_err(|_| HostError::new("herdr-app is shutting down"))
            })
        })
        .async_function("nextSystemNotificationClick", move |_| {
            let rx = clicks
                .get_or_init(|| crate::alert::listen(&click_mod))
                .clone();
            Ok(async move {
                let tag = rx
                    .recv()
                    .await
                    .map_err(|_| HostError::new("herdr-app is shutting down"))?;
                Ok(HostObject::new().field("tag", tag).into())
            })
        });
    module.declarations(DECLARATIONS)
}

/// Initialize the runtime's fixed dark palette and configured font.
pub fn init(cx: &mut App) {
    herdr_shell::init(cx);
    apply_theme(cx);
}

/// Maps the theme onto the tokens mods read through `cx.theme().colors`.
pub fn apply_theme(cx: &mut App) {
    let t = crate::settings::theme();
    let g = |k: &str| t.get(k).cloned().unwrap_or_default();
    let palette = json!({
        "background": g("background"), "foreground": g("foreground"),
        "surface": g("surface"), "surface_foreground": g("foreground"),
        "primary": g("accent"), "primary_foreground": g("accent_foreground"),
        "secondary": g("raised"), "secondary_foreground": g("foreground"),
        "muted": g("raised"), "muted_foreground": g("muted"),
        "accent": g("hover"), "accent_foreground": g("foreground"),
        "destructive": g("blocked"), "destructive_foreground": g("background"),
        "border": g("border"), "input": g("input"), "ring": g("ring"),
        "selection": g("selection"),
    });
    match serde_json::from_value::<gpui_base::ColorTokens>(palette) {
        Ok(colors) => {
            let theme = gpui_base::Theme::global_mut(cx);
            theme.appearance = gpui_base::ThemeAppearance::Dark;
            theme.tokens.colors = colors;
        }
        Err(e) => tracing::error!("theme did not map onto mod tokens: {e}"),
    }
}

fn capabilities() -> Capabilities {
    let mut read_roots = vec![home()];
    if crate::wsl::active().is_some() {
        read_roots.push(os_home());
    }
    Capabilities::new()
        .read_roots(read_roots)
        .write_roots([app_dir()])
        .execute(ExecuteGrant::Unrestricted)
        .network(NetworkGrant::Unrestricted)
        .storage(true)
        .clipboard_read(true)
        .clipboard_write(true)
}

/// Checks exercise shared state in memory, without reading or writing the person's
/// file. A check still loads the mod for real, so mods are told (`herdr.checking()`)
/// and its exec and write side effects warn.
pub fn install_check_policy() {
    CHECKING.with(|c| c.set(true));
    shared_store::use_memory();
    install_policy();
}

/// What mods may touch, and the `herdr` module they import.
pub fn install_policy() -> async_channel::Receiver<Request> {
    herdr_shell::policy::update_default(|p| {
        p.with_capabilities(capabilities())
            .with_host_module(module(
                Instance {
                    name: String::new(),
                    props: Value::Null,
                },
                0,
            ))
            .expect("herdr module is valid")
    });
    let (tx, rx) = async_channel::unbounded();
    let _ = REQUESTS.set(tx);
    rx
}

/// Gives the next mod copy to load a policy of its own: its `herdr` module
/// (its props, its identity) and its localStorage file. The shell hands every
/// view a copy of the default, so each copy needs a fresh policy for its host
/// module. Persistent storage is shared by path.
/// Readies the next load of `inst`; returns the copy's number (for commands).
pub fn prepare_load(inst: &Instance) -> u64 {
    let (copy, policy) = mod_policy(inst);
    herdr_shell::policy::set_default(policy);
    copy
}

fn mod_policy(inst: &Instance) -> (u64, herdr_shell::policy::Policy) {
    let copy = COPY_SEQ.with(|s| {
        s.set(s.get() + 1);
        s.get()
    });
    let path = crate::workspace::mod_store_path(&app_dir(), &inst.name, &inst.props);
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    let policy = herdr_shell::policy::Policy::new()
        .with_application(inst.key())
        .with_capabilities(capabilities())
        .with_shared_storage_path(path)
        .with_host_module(module(inst.clone(), copy))
        .expect("herdr module is valid");
    (copy, policy)
}

pub fn handle_link(
    name: &str,
    dir: &Path,
    click: &Value,
    window: &mut gpui::Window,
    cx: &mut App,
) -> impl std::future::Future<Output = anyhow::Result<String>> + use<> {
    use std::{
        future::{Future, poll_fn},
        pin::pin,
        task::Poll,
    };
    let (_, policy) = mod_policy(&Instance {
        name: name.to_owned(),
        props: Value::Null,
    });
    let call = herdr_shell::ShellRuntime::call_module(
        dir,
        "link.js",
        "handleLink",
        click,
        Rc::new(policy),
        window,
        cx,
    );
    let timeout = cx.background_executor().timer(Duration::from_secs(30));
    async move {
        let mut call = pin!(call);
        let mut timeout = pin!(timeout);
        poll_fn(|cx| {
            if let Poll::Ready(result) = call.as_mut().poll(cx) {
                return Poll::Ready(result);
            }
            timeout.as_mut().poll(cx).map(|()| {
                Err(anyhow::anyhow!(
                    "The link handler did not answer within 30 seconds."
                ))
            })
        })
        .await
    }
}

pub fn check_link_mod(dir: &Path) -> anyhow::Result<bool> {
    let has_link = dir.join("link.js").is_file();
    let standalone = has_link && !dir.join("main.js").is_file();
    let source = std::fs::read_to_string(dir.join("mod.json"));
    let rules = parse_link_rules(&source, standalone).map_err(anyhow::Error::msg)?;
    anyhow::ensure!(
        rules.is_empty() || has_link,
        "mod.json declares link_handlers but link.js is missing"
    );
    let handles_links = standalone || !rules.is_empty();
    if handles_links {
        herdr_shell::ShellRuntime::check_module(dir, "link.js", "handleLink")?;
    }
    Ok(handles_links)
}

fn picked_files(paths: Option<Vec<PathBuf>>) -> herdr_shell::HostResult {
    let Some(paths) = paths.filter(|paths| !paths.is_empty()) else {
        return Ok(HostValue::Null);
    };
    paths
        .into_iter()
        .map(|path| {
            path.into_os_string()
                .into_string()
                .map(HostValue::Str)
                .map_err(|_| HostError::new("a selected file path is not valid UTF-8"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(HostValue::Array)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whistle_dispatch_keeps_overlay_focus_changes_in_command_order() {
        let (_, effects) = whistle_input(7, Value::Null, || {
            input_request(
                7,
                Request::Run {
                    name: "pane.focus".into(),
                    args: Value::Null,
                },
            );
            input_request(
                7,
                Request::OpenOverlay {
                    id: "edit".into(),
                    spec: json!({"mod": "nix-space-edit"}),
                },
            );
            input_request(7, Request::CloseOverlay { id: "edit".into() });
        });
        assert!(matches!(effects.as_slice(), [
            Request::Run { name, .. },
            Request::OpenOverlay { id, .. },
            Request::CloseOverlay { id: closed },
        ] if name == "pane.focus" && id == "edit" && closed == id));
        assert!(WHISTLE_INPUT.with_borrow(|input| input.is_none()));
    }

    #[test]
    fn wsl_host_exec_preserves_explicit_cwd_and_guest_output_bytes() {
        let cwd = Path::new(r"C:\Users\Alice Smith\repo");
        let command =
            wsl_host_command(&["-e".into(), "pwd".into()], Some(cwd.to_str().unwrap())).unwrap();
        assert_eq!(command.get_current_dir(), Some(cwd));
        assert_eq!(exec_output(b"a\0b\r\n", false), "a\0b\r\n");
        let list: Vec<u8> = "Ubuntu\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(exec_output(&list, true), "Ubuntu\n");
    }

    #[test]
    fn link_check_requires_the_named_export_without_running_the_module() {
        let dir = crate::test_tmp().join(format!("herdr-link-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let entry = dir.join("link.js");
        std::fs::write(&entry, "export default function handleLink() {}").unwrap();
        let error = check_link_mod(&dir).unwrap_err().to_string();
        assert!(error.contains("handleLink"), "{error}");

        std::fs::write(
            dir.join("implementation.js"),
            r#"
            throw new Error("dependency ran");
            export function open() { throw new Error("handler ran"); }
        "#,
        )
        .unwrap();
        std::fs::write(
            &entry,
            r#"
            throw new Error("module ran");
            export { open as handleLink } from "./implementation.js";
        "#,
        )
        .unwrap();
        assert!(check_link_mod(&dir).unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn scan_and_check_reject_a_broken_manifest_when_the_mod_handles_links() {
        let root = std::env::temp_dir().join(format!("herdr-link-manifest-{}", std::process::id()));
        let dir = root.join("example");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.js"), "export default class {}").unwrap();
        std::fs::write(dir.join("mod.json"), r#"{"place":"none",}"#).unwrap();

        let views = scan_dir(&root, "", &BTreeMap::new());
        assert!(
            !check_link_mod(&dir).unwrap(),
            "a plain view still runs the normal view check"
        );
        assert!(views["example"].manifest_error.is_none());

        std::fs::write(dir.join("link.js"), "export function helper() {}").unwrap();
        assert!(
            !check_link_mod(&dir).unwrap(),
            "a view with an ordinary helper still uses the view check"
        );
        let helpers = scan_dir(&root, "", &views);
        assert!(helpers["example"].manifest_error.is_none());

        let manifest = dir.join("mod.json");
        std::fs::write(
            &manifest,
            r#"{"link_handlers":[{"kind":"url","pattern":"^http://localhost:"}]}"#,
        )
        .unwrap();
        assert!(
            check_link_mod(&dir)
                .unwrap_err()
                .to_string()
                .contains("handleLink")
        );

        std::fs::remove_file(dir.join("main.js")).unwrap();
        std::fs::write(&manifest, r#"{"place":"none",}"#).unwrap();
        let error = check_link_mod(&dir).unwrap_err().to_string();
        assert!(error.starts_with("mod.json:"), "{error}");
        let links = scan_dir(&root, "", &views);
        assert_eq!(
            links["example"].manifest_error.as_deref(),
            Some(error.as_str())
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_nonobject_link_manifest_is_rejected_and_keeps_working_rules() {
        let root =
            std::env::temp_dir().join(format!("herdr-link-manifest-object-{}", std::process::id()));
        let dir = root.join("example");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("link.js"), "export function handleLink() {}").unwrap();
        let manifest = dir.join("mod.json");
        std::fs::write(
            &manifest,
            r#"{"link_handlers":[{"kind":"url","pattern":"^http://localhost:"}]}"#,
        )
        .unwrap();
        let original = scan_dir(&root, "", &BTreeMap::new());
        assert_eq!(original["example"].link_rules.len(), 1);

        for invalid in ["[]", "null", "\"rules\"", "7", "false"] {
            std::fs::write(&manifest, invalid).unwrap();
            let error = "mod.json: expected a top-level object";
            assert_eq!(check_link_mod(&dir).unwrap_err().to_string(), error);
            let found = scan_dir(&root, "", &original);
            assert_eq!(found["example"].manifest_error.as_deref(), Some(error));
            assert!(Rc::ptr_eq(
                &found["example"].link_rules,
                &original["example"].link_rules
            ));
        }

        std::fs::write(&manifest, "{}").unwrap();
        assert!(check_link_mod(&dir).unwrap());
        let found = scan_dir(&root, "", &original);
        assert!(found["example"].link_rules.is_empty());
        assert!(found["example"].manifest_error.is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_input_selection_uses_the_theme_selection_colour() {
        let mut tokens = gpui_base::SemanticThemeTokens::default();
        tokens.colors.accent = gpui::hsla(0.1, 0.5, 0.5, 1.0);
        tokens.colors.selection = gpui::hsla(0.6, 0.5, 0.5, 0.3);

        let style = gpui_base::input::InputEditorStyle::default().resolved(&tokens);

        assert_eq!(style.selection, tokens.colors.selection);
    }

    #[test]
    fn remote_preview_falls_back_when_the_shell_reader_is_unavailable() {
        let path = r"C:\test/a [b]'é.txt";
        for shell in [
            Ok((126, vec![], vec![])),
            Ok((127, vec![], vec![])),
            Err("cannot start sh: program not found".into()),
        ] {
            let mut commands = [
                ("sh", shell),
                ("powershell.exe", Ok((0, b"preview".to_vec(), vec![]))),
            ]
            .into_iter();
            let text = read_remote_with(path, |command, args| {
                let (expected, result) = commands.next().expect("unexpected remote command");
                assert_eq!(command, expected);
                match command {
                    "sh" => assert_eq!(args[3], path),
                    "powershell.exe" => {
                        assert_eq!(&args[..2], ["-NoProfile", "-Command"]);
                        assert!(args[2].contains(r"$path = 'C:\test\a [b]''é.txt'"));
                    }
                    _ => unreachable!(),
                }
                result
            })
            .unwrap();
            assert_eq!(text.as_deref(), Some("preview"));
            assert!(commands.next().is_none());
        }
    }

    #[test]
    fn remote_preview_returns_shell_reads_misses_and_transport_errors() {
        let long_path = format!("C:/test/{}/{}/README.md", "a".repeat(150), "b".repeat(150));
        for (path, shell, expected) in [
            (
                "/c/test/README.md",
                Ok((0, b"preview".to_vec(), vec![])),
                Ok(Some("preview".into())),
            ),
            (
                &long_path,
                Ok((0, b"preview".to_vec(), vec![])),
                Ok(Some("preview".into())),
            ),
            ("/test/README.md", Ok((1, vec![], vec![])), Ok(None)),
            (
                "/test/README.md",
                Err("sh took longer than 30 s".into()),
                Err("sh took longer than 30 s".into()),
            ),
        ] {
            let mut reply = Some(shell);
            let actual = read_remote_with(path, |command, args| {
                assert_eq!(command, "sh");
                assert_eq!(args[3], path);
                reply.take().expect("unexpected retry")
            });
            assert_eq!(actual, expected);
        }
    }

    #[test]
    #[cfg(unix)]
    fn remote_preview_confirms_only_windows_shell_misses() {
        for (os, expected) in [("Windows_NT", Some("preview")), ("Linux", None)] {
            let path = r"C:\test\don't.md";
            let actual = read_remote_with(path, |command, args| {
                if command == "sh" {
                    let output = std::process::Command::new("sh")
                        .args(args)
                        .env("OS", os)
                        .output()
                        .unwrap();
                    return Ok((output.status.code().unwrap(), output.stdout, output.stderr));
                }
                assert_eq!(command, "powershell.exe");
                assert!(args[2].contains(r"$path = 'C:\test\don''t.md'"));
                Ok((0, b"preview".to_vec(), vec![]))
            })
            .unwrap();
            assert_eq!(actual.as_deref(), expected);
        }
    }

    #[test]
    fn remote_preview_guards_windows_pipe_paths_before_metadata_checks() {
        for path in [
            r"\\.\pipe\preview",
            r"//localhost/pipe/preview",
            r"\\..\localhost\pipe\preview",
            r"//../localhost/pipe/preview",
            r"\\localhost\\IPC$\preview",
            r"\\localhost\c$\..\pipe\preview",
            r"\\.\C:\..\pipe\preview",
            r"\\.\UNC\localhost\c$\..\pipe\preview",
            r"\\?\UNC\localhost\.\pipe\preview",
            r"FileSystem::\\?\GLOBALROOT\Device\NamedPipe\preview",
            r"FileSystem::FileSystem::\\.\pipe\preview",
            r"Microsoft.PowerShell.Core\FileSystem::FileSystem::\\.\pipe\preview",
            r"\\localhost\pipe\{preview,preview}",
            r"\??\pipe\preview",
        ] {
            let actual = read_remote_with(path, |command, args| {
                assert_eq!(command, "sh");
                assert_eq!(args.len(), 2);
                Ok((1, vec![], vec![]))
            });
            assert_eq!(actual, Ok(None), "{path}");
        }
        for path in [
            r"C:\pipe\file",
            r"\\server\share\folder\..\pipe\file",
            r"\\?\C:\pipe\file",
            r"\\?\UNC\server\share\file",
        ] {
            assert!(windows_preview_path_allowed(path), "{path}");
        }
    }

    #[test]
    fn picked_files_keep_the_pickers_order_and_cancel_is_null() {
        let picked = picked_files(Some(vec!["/b/2.txt".into(), "/a/1.txt".into()])).unwrap();
        assert_eq!(from_host(&picked), json!(["/b/2.txt", "/a/1.txt"]));
        assert_eq!(picked_files(None).unwrap(), HostValue::Null);
        assert_eq!(picked_files(Some(vec![])).unwrap(), HostValue::Null);
    }

    #[cfg(unix)]
    #[test]
    fn picked_files_rejects_a_path_that_would_name_a_different_file_after_conversion() {
        use std::os::unix::ffi::OsStringExt;

        let exact = "/a/bad-\u{fffd}.txt";
        let invalid = std::ffi::OsString::from_vec(b"/a/bad-\xff.txt".to_vec());
        let picked = picked_files(Some(vec![exact.into()])).unwrap();
        assert_eq!(from_host(&picked), json!([exact]));
        assert!(picked_files(Some(vec![exact.into(), invalid.into()])).is_err());
    }

    #[test]
    fn exec_timeout_defaults_caps_and_rejects_invalid_values() {
        assert_eq!(exec_limit(None).unwrap(), EXEC_LIMIT);
        assert_eq!(
            exec_limit(Some(
                &HostObject::new().field("timeout", HostValue::Null).into()
            ))
            .unwrap(),
            EXEC_LIMIT
        );
        let options = |ms| HostObject::new().field("timeout", ms).into();
        assert_eq!(
            exec_limit(Some(&options(1250.0))).unwrap(),
            Duration::from_millis(1250)
        );
        assert_eq!(exec_limit(Some(&options(900_000.0))).unwrap(), EXEC_MAX);
        for ms in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(exec_limit(Some(&options(ms))).is_err());
        }
        assert!(exec_limit(Some(&HostObject::new().field("timeout", "30").into())).is_err());
    }

    #[test]
    fn hc_runs_the_core_the_app_uses_even_without_an_hc_link() {
        const CHILD: &str = "HERDR_TEST_HC_IS_THE_CORE";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "mods::tests::hc_runs_the_core_the_app_uses_even_without_an_hc_link",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let dir = std::env::temp_dir().join(format!("herdr-hc-is-the-core-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(unix)]
        let core = {
            use std::os::unix::fs::PermissionsExt;
            let core = dir.join("herdr-core");
            std::fs::write(&core, "#!/bin/sh\necho \"the chosen core: $*\"\n").unwrap();
            std::fs::set_permissions(&core, std::fs::Permissions::from_mode(0o755)).unwrap();
            core
        };
        #[cfg(windows)]
        let core = {
            let core = dir.join("herdr-core.cmd");
            std::fs::write(&core, "@echo the chosen core: %*\r\n").unwrap();
            core
        };
        crate::core_bin::use_core(core);
        let (code, stdout, stderr) =
            run_blocking("hc", &["ls".into()], None, Duration::from_secs(5)).unwrap();
        assert_eq!(
            (code, stdout.trim()),
            (0, "the chosen core: ls"),
            "{stderr}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn exec_uses_the_requested_deadline_and_reports_it() {
        let args = ["-c".into(), "sleep 0.15; printf done".into()];
        let error = run_blocking("sh", &args, None, Duration::from_millis(30)).unwrap_err();
        assert!(error.contains("0.03 s"), "{error}");
        let (code, stdout, _) = run_blocking("sh", &args, None, Duration::from_secs(2)).unwrap();
        assert_eq!((code, stdout.as_str()), (0, "done"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn exec_keeps_a_background_job_running() {
        const CHILD: &str = "HERDR_TEST_BACKGROUND_EXEC";
        if std::env::var_os(CHILD).is_some() {
            let args = ["--noprofile", "--norc", "-ic", "printf ready"].map(String::from);
            let (code, stdout, stderr) =
                run_blocking("/bin/bash", &args, None, Duration::from_secs(2)).unwrap();
            assert_eq!((code, stdout.as_str()), (0, "ready"), "{stderr}");
            return;
        }

        // util-linux `script` gives Bash a real controlling PTY; some desktops don't have it.
        if std::process::Command::new("script")
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("skipped: util-linux script is not installed");
            return;
        }
        // Give Bash a real controlling PTY and run the test in a background job.
        let output = std::process::Command::new("timeout")
            .args([
                "15s",
                "script",
                "-qec",
                r#"exec /bin/bash --noprofile --norc -mc '
                    "$HERDR_TEST_BINARY" --exact mods::tests::exec_keeps_a_background_job_running &
                    child=$!
                    wait "$child"
                    status=$?
                    if [ "$status" -ne 0 ]; then
                        jobs -l
                        kill -KILL -- "-$child" 2>/dev/null || :
                    fi
                    exit "$status"
                '"#,
                "/dev/null",
            ])
            .env(CHILD, "1")
            .env("HERDR_TEST_BINARY", std::env::current_exe().unwrap())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "background job: {}\n{}{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn exec_returns_real_output_and_errors_under_the_test_scheduler(
        _cx: &mut gpui::TestAppContext,
    ) {
        let result = exec_future(
            "sh".into(),
            vec!["-c".into(), "printf out; printf err >&2; exit 7".into()],
            None,
            None,
            EXEC_LIMIT,
        )
        .await
        .unwrap();
        assert!(matches!(result.get("code"), Some(HostValue::Number(7.0))));
        assert!(matches!(result.get("stdout"), Some(HostValue::Str(s)) if s == "out"));
        assert!(matches!(result.get("stderr"), Some(HostValue::Str(s)) if s == "err"));
        assert!(
            exec_future(
                "herdr_test_missing_command_638".into(),
                vec![],
                None,
                None,
                EXEC_LIMIT
            )
            .await
            .is_err()
        );
        let error = exec_future(
            "sh".into(),
            vec!["-c".into(), "sleep 0.15; printf late".into()],
            None,
            None,
            Duration::from_millis(30),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("0.03 s"), "{error}");
    }

    #[test]
    fn live_reads_ignore_unread_inputs_and_keep_pending_changes() {
        let mut revisions = HashMap::new();
        let mut list = LiveReads::default();
        let mut chrome = LiveReads::default();
        list.record("agents", &revisions);
        chrome.record("layout", &revisions);
        revisions.insert("terminals".into(), 1);
        assert!(!list.changed(&revisions));
        assert!(!chrome.changed(&revisions));
        revisions.insert("agents".into(), 1);
        // A callback reading the new snapshot must not swallow a pending redraw.
        list.record("agents", &revisions);
        assert!(list.changed(&revisions));
        assert!(!chrome.changed(&revisions));
        assert!(!list.changed(&revisions));
        // Dependencies first read by a child or a callback remain subscribed.
        list.record("focused", &revisions);
        revisions.insert("focused".into(), 1);
        assert!(list.changed(&revisions));
    }

    #[test]
    fn a_shared_value_redraws_only_the_copies_that_read_it() {
        let root = if cfg!(target_os = "linux") {
            crate::test_tmp()
        } else {
            std::env::temp_dir()
        };
        let dir = root.join(format!("herdr-shared-reads-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let _ = std::fs::remove_file(dir.join("shared.json"));
        let shared_path = dir.join("shared.json");
        std::thread::spawn(move || {
            shared_store::load_fixture(shared_path);
            let (theme, list) = (
                Rc::new(RefCell::new(LiveReads::default())),
                Rc::new(RefCell::new(LiveReads::default())),
            );
            LIVE_READS.with_borrow_mut(|copies| {
                copies.insert(1, Rc::downgrade(&theme));
                copies.insert(2, Rc::downgrade(&list));
            });
            record(&theme, &shared_key("test.theme"));
            record(&list, &shared_key("test.sort"));
            set_shared("test.theme".into(), json!("light"));
            set_shared("test.sort".into(), json!("size"));
            assert!(snapshot_changed(1) && snapshot_changed(2));
            set_shared("test.sort".into(), json!("name"));
            assert!(!snapshot_changed(1), "a key it never read");
            assert!(snapshot_changed(2));
            set_shared("test.sort".into(), json!("name"));
            assert!(!snapshot_changed(2), "the same value is no change");
            set_shared("test.theme".into(), json!("dark"));
            assert!(snapshot_changed(1));
            assert!(!snapshot_changed(2));
            finish_shared();
        })
        .join()
        .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn selection_snapshots_survive_core_refresh() {
        std::thread::spawn(|| {
            let list = json!([{"address":"t1"}, {"address":"t2"}]);
            publish_terminals(list.clone());
            let selection = json!({"start":{"row":5,"col":2},"end":{"row":1,"col":8}});
            publish_selection("t1", selection.clone());
            publish_terminals(list);
            SNAPSHOT.with_borrow(|s| {
                assert_eq!(s.terminals[0]["selection"], selection);
                assert_eq!(s.terminals[1]["selection"], Value::Null);
            });
            publish_selection("t1", Value::Null);
            SNAPSHOT.with_borrow(|s| assert_eq!(s.terminals[0]["selection"], Value::Null));
        })
        .join()
        .unwrap();
    }

    #[test]
    fn panes_expose_program_background_without_a_window_scope() {
        std::thread::spawn(|| {
            publish_panes(json!([{"pane":"p1"}, {"pane":"p2"}]));
            assert!(publish_pane_program_background(
                "p1",
                Some(crate::vt::Rgb(24, 87, 149))
            ));
            let panes = read(&RefCell::new(LiveReads::default()), "panes", |s| &s.panes);
            assert_eq!(
                panes,
                to_host(&json!([
                    {"pane":"p1", "program_background":"#185795"},
                    {"pane":"p2", "program_background":null},
                ]))
            );
        })
        .join()
        .unwrap();
    }

    #[test]
    fn equal_snapshots_do_not_refresh_readers() {
        std::thread::spawn(|| {
            let reads = Rc::new(RefCell::new(LiveReads::default()));
            LIVE_READS.with_borrow_mut(|copies| {
                copies.insert(1, Rc::downgrade(&reads));
            });
            read(&reads, "agents", |s| &s.agents);
            assert!(!snapshot_changed(1));
            assert!(!publish_agents(json!([])));
            assert!(!snapshot_changed(1));
            assert!(publish_terminals(json!([{"address":"t1"}])));
            assert!(!snapshot_changed(1));
            assert!(publish_agents(json!([{"address":"t1","status":"working"}])));
            assert!(snapshot_changed(1));
            assert!(!snapshot_changed(1));
            assert!(!publish_agents(
                json!([{"address":"t1","status":"working"}])
            ));
            assert!(!snapshot_changed(1));
            drop(reads);
            assert!(!snapshot_changed(1));
        })
        .join()
        .unwrap();
    }

    #[test]
    fn loading_copies_reclaims_closed_command_channels_without_dispatch() {
        std::thread::spawn(|| {
            let inst = Instance {
                name: "test".into(),
                props: Value::Null,
            };
            let live = module(inst.clone(), 1);
            for copy in 2..102 {
                drop(module(inst.clone(), copy));
                COMMANDS.with_borrow(|commands| assert!(commands.len() <= 2));
            }
            drop(live);
            let last = module(inst, 102);
            COMMANDS.with_borrow(|commands| assert_eq!(commands.len(), 1));
            drop(last);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn keyboard_focus_is_opt_in_and_commands_only_reach_the_shown_copy() {
        for metadata in [json!({}), json!({"focusable": false})] {
            assert!(!serde_json::from_value::<Hint>(metadata).unwrap().focusable);
        }
        assert!(
            serde_json::from_value::<Hint>(json!({"focusable": true}))
                .unwrap()
                .focusable
        );

        let (first_tx, first) = async_channel::unbounded();
        let (second_tx, second) = async_channel::unbounded();
        let (hidden_tx, hidden) = async_channel::unbounded();
        COMMANDS.with_borrow_mut(|c| {
            *c = vec![
                (1, "same-mod".into(), first_tx),
                (2, "same-mod".into(), second_tx),
                (3, "same-mod".into(), hidden_tx),
            ]
        });
        set_shown_copies([1, 2].into());
        assert!(send_command_to(2, "focus"));
        assert_eq!(second.try_recv().unwrap(), "focus");
        assert!(first.is_empty());
        assert!(hidden.is_empty());
        assert!(!send_command_to(3, "focus"));
        assert!(!send_command_to(99, "focus"));
        // Existing mod key bindings still broadcast to every shown copy.
        assert!(send_command("same-mod", "existing-key"));
        assert_eq!(first.try_recv().unwrap(), "existing-key");
        assert_eq!(second.try_recv().unwrap(), "existing-key");
        assert!(hidden.is_empty());
        COMMANDS.with_borrow_mut(Vec::clear);
        set_shown_copies(Default::default());
    }

    #[cfg(unix)]
    #[test]
    fn known_agents_uses_snapshot_and_refreshes_changed_commands() {
        let snapshot = vec![json!({"key": "claude", "run": ["herdr_issue57_not_installed"]})];
        let first = std::thread::spawn(move || known_agents(None, snapshot))
            .join()
            .unwrap()
            .unwrap();
        assert_eq!(first[0]["run"], json!(["herdr_issue57_not_installed"]));
        assert_eq!(first[0]["installed"], false);
        let snapshot = vec![
            json!({"key": "claude", "run": ["printf"]}),
            json!({"key": "claude-alt", "run": ["printf"]}),
        ];
        let next = std::thread::spawn(move || known_agents(None, snapshot))
            .join()
            .unwrap()
            .unwrap();
        assert_eq!(next.as_array().unwrap().len(), 2);
        assert_eq!(next[0]["installed"], true);
        assert_eq!(next[1]["key"], "claude-alt");
        assert_eq!(next[1]["installed"], true);
    }

    #[test]
    fn navigation_follows_mod_order() {
        let available = || vec!["t1".into(), "t2".into(), "t3".into()];
        AGENT_ORDER.with(|s| s.borrow_mut().clear());
        assert_eq!(agent_order(available()), available());
        AGENT_ORDER
            .with(|s| *s.borrow_mut() = vec!["t3".into(), "gone".into(), "t1".into(), "t3".into()]);
        assert_eq!(agent_order(available()), vec!["t3", "t1", "t2"]);
        assert!(agent_order(Vec::new()).is_empty());
        AGENT_ORDER.with(|s| *s.borrow_mut() = vec!["t2".into(), "t1".into(), "t3".into()]);
        assert_eq!(agent_order(available()), vec!["t2", "t1", "t3"]);
        AGENT_ORDER.with(|s| s.borrow_mut().clear());
    }
}
