mod setup;
pub(crate) use setup::{connect_configured, open as show_setup};

use crate::core::Core;
use crate::model::Model;
use crate::mods;

use crate::window::configuration::layouts::install_layouts;
use crate::window::session::launch::Launches;
use crate::window::session::{history, launch::reopen};
use crate::window::{AppWindow, Watched, workspace_file};
use crate::workspace::settings;
use gpui::*;
use herdr_shell::ShellRuntime;
use serde_json::json;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

impl AppWindow {
    pub fn new(
        core: Arc<Core>,
        requests: mods::WindowRequests,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let file_events = crate::workspace::watch::FileEvents::start(
            &crate::workspace::app_dir(),
            #[cfg(test)]
            cx.background_executor().clone(),
        );
        Self::with_file_events(core, requests, file_events, "main", window, cx)
    }

    pub(in crate::window) fn with_file_events(
        core: Arc<Core>,
        requests: mods::WindowRequests,
        file_events: Option<crate::workspace::watch::FileEvents>,
        initial_layout: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let runtime = ShellRuntime::new()
            .map_err(|e| tracing::error!("script runtime failed, mods are off: {e:#}"))
            .ok();
        if let (Some(runtime), Some(events)) = (&runtime, &file_events) {
            runtime.set_source_revision_provider(events.revision_provider());
        }
        mods::note_fonts(cx);
        let seen = std::fs::read_to_string(workspace_file("seen.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let mut w = AppWindow {
            core,
            runtime,
            reload: Default::default(),
            chrome: crate::workspace::main_layout(),
            layout_name: initial_layout.into(),
            agent: None,
            agent_focused: None,
            swapped: HashMap::new(),
            floating: Default::default(),
            pane_drag: None,
            pane_grip_hover: None,
            pane_grip_rows: RefCell::default(),
            win_drag: None,
            history: history::History::default(),
            closed: reopen::Closed::default(),
            model: Model::default(),
            terms: HashMap::new(),
            copies: HashMap::new(),
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            browser: Default::default(),
            overlays: Vec::new(),
            inline_focus: None,
            toast_scroll: ScrollHandle::new(),
            folders: mods::scan(&BTreeMap::new()),
            links: Default::default(),
            seen,
            bounds: Default::default(),
            hidden_fit: Default::default(),
            dividers: Default::default(),
            written_layout: String::new(),
            file_chrome: crate::workspace::main_layout(),
            option_projection: None,
            option_projection_dirty: false,
            written_state: String::new(),
            layout_file_ok: true,
            written_view: String::new(),
            person: settings::Person::default(),
            notification_prefix: format!(
                "herdr-app/{:x}/",
                SystemTime::UNIX_EPOCH
                    .elapsed()
                    .unwrap_or_default()
                    .as_nanos()
            ),
            notification_actions: VecDeque::new(),
            shared_activity: Default::default(),
            watched: Watched::default(),
            inventory: Default::default(),
            directories: Default::default(),
            core_generation: 0,
            launches: Launches::default(),
            documents_watching: false,
            draining: false,
            terminal_changes: Default::default(),
            documents: {
                let mut local = crate::core::sync::Slot::default();
                local.connection(true, None, None);
                [(String::new(), local)].into()
            },
            initial_view: std::fs::read_to_string(workspace_file("view.json"))
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok()),
            pointer: Point::default(),
            host: requests.host,
            whistle_pane_hover: None,
            fullscreen: None,
            screen: Default::default(),
            drag_from: None,
            titlebar_applied: None,
            // Windows open opaque: leave the platform alone until a layout asks for blur.
            blur_applied: false,
            focused_pane: None,
            focused_block: None,
            synced_model_pane: None,
            window_terminal: None,
            tab_shown: true,
            pane_history: Vec::new(),
            window_active: true,
            file_events,
            polls: 0,
            focus: cx.focus_handle(),
            _tasks: Vec::new(),
            _focus_lost: None,
            _place: None,
            place_write: None,
            _visibility: None,
        };
        w.observe_window(window, cx);
        crate::workspace::programs::install_icons();
        install_layouts(&w.host);
        w.load_initial_layout(window, cx);
        #[cfg(target_os = "macos")]
        crate::platform::macos::refresh_menus(cx);
        w.publish_snapshot(cx);
        w.publish_layout_options();
        w.watch_workspace(window, cx);
        w.receive_requests(requests.incoming, window, cx);
        w.watch_core(window, cx);
        w.reconnect_on_loss(window, cx);
        w.sync_views(window, cx);
        w.restore_focus(window, cx);
        cx.defer_in(window, |this, window, cx| {
            this.open_kept_windows(window, cx)
        });
        if mods::shared("frame.welcomed").is_none() {
            cx.defer_in(window, |this, window, cx| this.open_welcome(window, cx));
        }
        w
    }

    fn observe_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._focus_lost =
            Some(cx.on_focus_lost(window, |this, window, cx| this.restore_focus(window, cx)));
        self._place = Some(cx.observe_window_bounds(window, |this, window, cx| {
            if this.screen.normal()
                && let Some(t) = crate::window::placement::changed(window, cx)
            {
                this.place_write = Some(t);
            }
        }));
        // A hidden window draws no frames, so publish here rather than in render:
        // a mod's timer can see it and stop work nobody can see.
        self._visibility = Some(cx.observe_window_visibility(window, |this, _, window, cx| {
            if this.host.snapshots.publish_window(this.window_json(window)) {
                this.refresh_snapshot_mods(cx);
            }
        }));
        let closing = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            // macOS: the red button hides the app instead, so alerts keep ringing;
            // the Dock icon or a new launch brings it back, Cmd+Q quits.
            if cfg!(target_os = "macos") {
                cx.hide();
                return false;
            }
            let _ = closing.update(cx, |this, cx| {
                this.drain_documents(window, cx);
                this.close_mods_now(
                    std::time::Instant::now() + Duration::from_millis(250),
                    window,
                    cx,
                );
                this.save_placement(window, cx);
            });
            true
        });
    }
    pub(in crate::window) fn open_welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A window over the live app (nothing dims), centered and movable:
        // each step changes what's behind it, and a click beside it doesn't end it.
        let spec = json!({ "mod": "frame-welcome", "kind": "window", "width": 660, "height": 600 });
        self.open_overlay(mods::new_overlay_id(), spec, window, cx);
    }
}
