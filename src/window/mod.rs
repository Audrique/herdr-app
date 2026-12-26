//! Desktop window, active tab and mounted views. Keys, mods, menus and
//! control requests all enter through the same command dispatcher.

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub(crate) mod browser;
mod commands;
mod configuration;
mod input;
pub(crate) mod placement;
mod render;
mod session;
mod startup;
mod views;

use crate::core::Core;
use crate::layout::{
    Axis, Background as Paint, Content, Fit, HeaderContent, Kind, Line, Node, PaneFrame,
    Size as Span,
};
use crate::layout_sync;
use crate::model::{self, Model, Tab};
use crate::mods::{self, Found, Instance, Request};
use crate::terminal::{TerminalEvent, TerminalView, scroll_target};
use crate::workspace::settings;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use herdr_shell::action::ShellAction;
use herdr_shell::{ShellRoot, ShellRuntime, Watcher};
use input::{floats, movable, pane_drag};
use launch::{FreshLaunch, Launches};
use project::LaunchSequence;
use render::{corners, pane_size};
use serde_json::{Value, json};
use session::{history, launch, project, reopen};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
pub(crate) use views::notifications::follow_notification_clicks;
use views::slots;

use commands::fill_ids;
#[cfg(test)]
use commands::{needs_model_pane, new_space_machine};
#[cfg(test)]
use configuration::layouts::read_state;
use configuration::layouts::{install_layouts, layout_path, state_path};
#[cfg(test)]
use configuration::watch::{changed_asset_paths, invalidate_image};
#[cfg(test)]
use input::dividers::{separator_line, traffic_light_divider_inset};
#[cfg(test)]
use input::navigation::swap_with_neighbor;
use input::navigation::{nearest, swap_by};
use input::{overlay_terminal_block, remember_pane, terminal_block};
use render::overlays::overlay_layout;
#[cfg(test)]
use render::overlays::position_popup;
use render::sheet_fit;
use render::tree::{apply_look, paint, shadow, sized};
#[cfg(test)]
use session::adoption::{adopt_layout, adopt_layouts, adoptable, adoption_id};
#[cfg(test)]
use session::changes::{kill_targets, legacy_terminal_core};
#[cfg(test)]
use session::folders::{FOLDER_FALLBACK, recheck};
use session::folders::{busy, folder_info};
#[cfg(test)]
use session::terminals::launch_failure;
use session::terminals::{program_of, running_argv};
#[cfg(test)]
use startup::reconnect_wait;
use views::overlays::{mod_overlay, terminal_menu_spec};
use views::recovery::{RESTART_MODS_AT, out_of_memory};

pub(crate) fn open(core: Arc<Core>, requests: async_channel::Receiver<Request>, cx: &mut App) {
    let (window_bounds, display_id) = placement::initial(cx);
    let options = WindowOptions {
        window_bounds: Some(window_bounds),
        display_id,
        // macOS: always see-through, so a layout can draw its own title bar
        // live; the app drags the window (window/titlebar.rs).
        titlebar: Some(TitlebarOptions {
            title: Some("Herdr".into()),
            // Windows: hidden for good (it can't change live); the app draws it.
            appears_transparent: cfg!(any(target_os = "macos", windows)),
            traffic_light_position: cfg!(target_os = "macos").then(|| point(px(12.0), px(7.0))),
        }),
        app_owns_titlebar_drag: cfg!(target_os = "macos"),
        // Linux: open with the title bar the shipped layouts draw. Turning the
        // system's off on the first render, while KWin maps the window, shrinks
        // it to 20x20; turning it on later (a "system" layout) is fine.
        window_decorations: Some(WindowDecorations::Client),
        // Herdr Dev and other side-by-side builds get their own dock icon.
        app_id: Some(
            std::env::var("HERDR_APP_ID")
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "herdr-app".into()),
        ),
        ..Default::default()
    };
    cx.open_window(options, |window, cx| {
        cx.new(|cx| AppWindow::new(core, requests, window, cx))
    })
    .expect("cannot open the Herdr window");
    cx.activate(true);
}

const HEADER_HEIGHT: f32 = 30.0;

fn c(name: &str) -> Hsla {
    settings::color_or_literal(name)
}

fn file(name: &str) -> PathBuf {
    crate::workspace::app_dir().join(name)
}

fn mtime(p: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(p).ok()?.modified().ok()
}

/// `Name key = value`, built rather than parsed: gpui's parser never returns
/// on a value with a character like `.` (a mod folder `a.b`), so names go in whole.
fn key_context(name: &'static str, key: &'static str, value: &str) -> KeyContext {
    let mut context = KeyContext::default();
    context.add(name);
    context.set(key, value.to_owned());
    context
}

fn write_atomic(path: &std::path::Path, text: &str) -> bool {
    match herdr_storage::write_atomic(path, text) {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!("cannot write {}: {error}", path.display());
            false
        }
    }
}

pub fn notify_recoveries(recovered: Vec<String>) {
    for name in recovered {
        mods::request(Request::OpenOverlay {
            id: mods::new_overlay_id(),
            spec: json!({ "kind": "toast", "notification": {
                "title": format!("Your edits are in {name}"),
                "body": "Herdr saved a copy before restoring the bundled files.",
                "level": "info",
                "timeout": 12000
            }}),
        });
    }
}

struct Term {
    view: Entity<TerminalView>,
    address: String,
    focus: FocusHandle,
    _sub: Subscription,
}

enum TerminalChange {
    Keep {
        space: String,
        tab: String,
        pane: String,
        name: String,
        target: Option<String>,
        axis: Axis,
    },
    Park,
    Undo {
        entry: u64,
        layout: Box<history::Layout>,
    },
}

struct PendingTerminalChange {
    change: TerminalChange,
    reply: std::sync::mpsc::Receiver<Result<(), String>>,
}

/// The slot of a terminal shown in a pane in place of its own (`<pane>#swap`).
const SWAP: &str = "#swap";

struct Copy {
    inst: Instance,
    /// Its number for commands (`mods::prepare_load`); 0 if it never loaded.
    id: u64,
    root: Option<Entity<ShellRoot>>,
    _watch: Option<Watcher>,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum OverlayKind {
    Dialog,
    Popup,
    Toast,
    /// Stays until closed, moves where it's dropped, comes to the front when
    /// pressed (`movable.rs`). Never holds the keyboard on its own.
    Window,
}

impl OverlayKind {
    /// Dialogs and popups hold the keyboard while open (Esc closes them).
    fn modal_keys(self) -> bool {
        matches!(self, OverlayKind::Dialog | OverlayKind::Popup)
    }
}

struct Overlay {
    id: String,
    kind: OverlayKind,
    previous_focus: Option<FocusHandle>,
    slot: String,
    at: Point<Pixels>,
    /// As designed; drawn at the current zoom. Up to 1: a share of the window.
    size: Size<f32>,
    expires: Option<Instant>,
    focus: FocusHandle,
    /// Blocks instead of one mod (terminals too), ids prefixed with the overlay's.
    layout: Option<Node>,
    /// `at: "top"`: centered, this far below the window's top.
    top: Option<f32>,
    /// As tall as its content (size.height is the most).
    fit: bool,
    /// A click beside it doesn't close it (the first-run welcome).
    modal: bool,
    /// `frame: "none"`: no border, corners, shadow or background; the mod draws its own.
    bare: bool,
    /// A window: where its top left is (None: centered) and its name (`key`).
    place: Option<Point<Pixels>>,
    key: Option<String>,
    /// Constrain app windows such as Welcome and Settings to the viewport.
    frame: bool,
}

/// State for one paint only: adapting to the viewport must not rewrite a
/// saved sidebar or utility panel width (including while dragging a divider).
#[derive(Default)]
struct LayoutPass {
    dividers: HashSet<(String, usize)>,
    sheet: Option<SheetFit>,
}

struct SheetFit {
    stacked: bool,
    min_work: f32,
}

enum DividerResize {
    Before,
    After,
    Both,
}

struct Drag {
    container: String,
    index: usize,
    axis: Axis,
}

#[derive(Default)]
struct Watched {
    settings: Option<SystemTime>,
    keys: Option<SystemTime>,
    client_keys: Option<crate::keys::source::Source>,
    programs: Option<SystemTime>,
}

pub struct AppWindow {
    core: Arc<Core>,
    runtime: Option<Rc<ShellRuntime>>,
    reload: views::recovery::Reloads,
    chrome: Node,
    /// Which layout `chrome` is (`layouts/<name>.json`).
    layout_name: String,
    /// The agent an `{ "agent": "focused" }` block shows (by address); any core
    /// terminal, so sub-agents outside workspaces work too.
    agent: Option<String>,
    /// The agent view that has the keyboard, so it's only taken on change.
    agent_focused: Option<String>,
    /// Panes showing another terminal for now (pane → address), e.g. a sub-agent
    /// looked at in place of its parent. Not saved; the pane keeps its own.
    swapped: HashMap<String, String>,
    floating: input::floats::FloatingBlocks,
    pane_drag: Option<pane_drag::PaneDrag>,
    pane_grip_hover: Option<String>,
    /// Each pane's top row the grip sits centered in: its top header, else a strip.
    pane_grip_rows: RefCell<HashMap<String, f32>>,
    /// A window (`kind: "window"` overlay) being pressed or dragged.
    win_drag: Option<movable::WinDrag>,
    history: history::History,
    closed: reopen::Closed,
    model: Model,
    /// Terminal views by block id (panes and chrome terminal blocks).
    terms: HashMap<String, Term>,
    /// Mod copies by slot (block id, `<stack>#header`, or `overlay:<id>`).
    copies: HashMap<String, Copy>,
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    browser: Option<browser::Session>,
    overlays: Vec<Overlay>,
    /// A mod editor underneath the modal stack, not a second owner of its input.
    inline_focus: Option<gpui::WeakFocusHandle>,
    toast_scroll: ScrollHandle,
    folders: BTreeMap<String, Found>,
    links: views::links::LinkHandlers,
    /// View placements and link enrollments already offered to a layout.
    seen: BTreeSet<String>,
    bounds: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    hidden_fit: pane_size::HiddenFit,
    dividers: input::dividers::Dividers,
    written_layout: String,
    /// The shown layout as its file has it; `chrome` is this plus the clicks
    /// (layout_sync.rs).
    file_chrome: Node,
    // The authored tree with clicks is kept in chrome. Only the projection is rendered.
    option_projection: Option<crate::layout::Projection>,
    option_projection_dirty: bool,
    written_state: String,
    /// Whether the shown layout's file read and parsed (or is simply
    /// missing): a broken one is never written over.
    layout_file_ok: bool,
    written_view: String,
    person: settings::Person,
    notification_prefix: String,
    notification_actions: VecDeque<(String, Value)>,
    /// What the last command made or why it didn't (for callers that wait for it).
    reply: Option<Value>,
    shared_activity: session::AgentActivity,
    watched: Watched,
    inventory: session::terminals::Inventory,
    directories: session::folders::Directories,
    /// Connection epoch: ignore replies from an old connection.
    core_generation: u64,
    launches: Launches,
    documents_watching: bool,
    draining: bool,
    terminal_changes: session::changes::TerminalChanges,
    /// Each machine owns a document; the empty key is this core.
    documents: std::collections::BTreeMap<String, crate::core::sync::Slot>,
    initial_view: Option<crate::mirror::View>,
    pointer: Point<Pixels>,
    whistle_pane_hover: Option<String>,
    /// Where a press on a `window_drag` node started, until it moves the window.
    drag_from: Option<Point<Pixels>>,
    titlebar_applied: Option<(crate::layout::Titlebar, Option<[f32; 2]>)>,
    blur_applied: bool,
    focused_pane: Option<String>,
    /// The mod block holding the keyboard for directional navigation.
    focused_block: Option<String>,
    synced_model_pane: Option<String>,
    /// A terminal block in a window (an overlay's layout) holding the keyboard.
    /// `focused()` reports it like a layout terminal block; the focused pane stays.
    window_terminal: Option<String>,
    /// Whether the last sync showed the tab, to hand it the keyboard back when a stack shows it again.
    tab_shown: bool,
    pane_history: Vec<String>,
    window_active: bool,
    /// Poll only when the workspace watcher is unavailable.
    file_events: Option<crate::workspace::watch::FileEvents>,
    polls: u64,
    focus: FocusHandle,
    _tasks: Vec<Task<()>>,
    /// Gives the keyboard back when what had it leaves the screen (`restore_focus`).
    _focus_lost: Option<Subscription>,
    /// Remembers where the window is (`place.rs`); the write waiting to settle.
    _place: Option<Subscription>,
    place_write: Option<Task<()>>,
    /// Tells mods when the window stops or starts being shown (`window().visible`).
    _visibility: Option<Subscription>,
}

/// A view drawn again only when it changed: a terminal's output then
/// redraws that terminal, not every mod and pane in the window.
pub(crate) fn cached<V: Render>(view: &Entity<V>) -> AnyElement {
    view.clone()
        .cached(StyleRefinement::default().size_full())
        .into_any_element()
}

pub(crate) fn shown_terminal(view: &Entity<TerminalView>, cx: &App) -> AnyElement {
    view.read(cx).mark_shown();
    cached(view)
}

/// What a terminal's folder last said about its repo, and what ran there then.
struct FolderCheck {
    at: Instant,
    cwd: String,
    busy: bool,
    /// A repo, or git couldn't say (a machine unreachable): worth a look again.
    repo: bool,
}

/// Set once the app starts quitting, the OS ending the session included: the
/// saved layout stays as it was.
pub static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Debug, PartialEq)]
enum SwapBy<'a> {
    Direction(&'a str),
    Target(&'a str),
}

fn home() -> String {
    crate::workspace::home().to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests;
