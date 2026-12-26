use crate::core::Core;
use crate::model::Model;
use crate::mods;
use crate::mods::Request;
use crate::window::configuration::layouts::install_layouts;
use crate::window::session::launch::Launches;
use crate::window::session::{history, reopen};
use crate::window::{AppWindow, Watched, workspace_file};
use crate::workspace::settings;
use gpui::*;
use herdr_shell::ShellRuntime;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

pub(in crate::window) fn reconnect_wait(
    distro: Option<&str>,
    failures: u32,
) -> (Duration, Option<String>) {
    match distro {
        Some(distro) => (
            Duration::from_secs(u64::from(failures.saturating_add(1).min(5))),
            (failures >= 3).then(|| format!("Waiting for WSL ({distro})…")),
        ),
        None => (Duration::from_secs(1), None),
    }
}

impl AppWindow {
    pub fn new(
        core: Arc<Core>,
        requests: async_channel::Receiver<Request>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let file_events = crate::workspace::watch::watch(
            &crate::workspace::app_dir(),
            #[cfg(test)]
            cx.background_executor().clone(),
        );
        Self::with_file_events(core, requests, file_events, "main", window, cx)
    }

    pub(in crate::window) fn with_file_events(
        core: Arc<Core>,
        requests: async_channel::Receiver<Request>,
        file_events: Option<crate::workspace::watch::FileEvents>,
        initial_layout: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let runtime = ShellRuntime::new(cx)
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
            browser: None,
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
            whistle_pane_hover: None,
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
        w._focus_lost =
            Some(cx.on_focus_lost(window, |this, window, cx| this.restore_focus(window, cx)));
        w._place = Some(cx.observe_window_bounds(window, |this, window, cx| {
            if let Some(t) = crate::window::placement::changed(window, cx) {
                this.place_write = Some(t);
            }
        }));
        // A hidden window draws no frames, so publish here rather than in render:
        // a mod's timer can see it and stop work nobody can see.
        w._visibility = Some(cx.observe_window_visibility(window, |this, _, window, cx| {
            if mods::publish_window(this.window_json(window)) {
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
            });
            crate::window::placement::save(window, cx);
            true
        });
        crate::workspace::programs::install_icons();
        install_layouts();
        w.load_initial_layout(window, cx);
        #[cfg(target_os = "macos")]
        crate::platform::macos::refresh_menus(cx);
        w.publish_snapshot(cx);
        w.publish_layout_options();
        w._tasks.push(cx.spawn_in(window, async move |this, cx| {
            loop {
                if this
                    .update_in(cx, |this, window, cx| this.poll_workspace(window, cx))
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
            }
        }));
        if let Some(events) = w.file_events.clone() {
            w._tasks.push(cx.spawn_in(window, async move |this, cx| {
                while let Ok(mut changed) = events.changes.recv().await {
                    // An editor's save is several events: take them together.
                    cx.background_executor()
                        .timer(Duration::from_millis(80))
                        .await;
                    while let Ok(more) = events.changes.try_recv() {
                        changed.extend(more);
                    }
                    if this
                        .update_in(cx, |this, window, cx| {
                            this.files_changed(changed, window, cx)
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }
        w._tasks.push(cx.spawn_in(window, async move |this, cx| {
            while let Ok(req) = requests.recv().await {
                let req = match req {
                    Request::Control { cmd, reply } => {
                        if let Some(path) = cmd.get("shot").and_then(Value::as_str) {
                            if this.upgrade().is_none() {
                                break;
                            }
                            (**cx).update(crate::terminal::flush_output_clock);
                            let body = match crate::commands::control::save_shot(
                                cx.window_handle(),
                                cx,
                                std::path::Path::new(path),
                            ) {
                                Ok(()) => json!({ "path": path }),
                                Err(error) => {
                                    json!({ "error": format!("cannot save screenshot: {error:#}") })
                                }
                            };
                            let _ = reply.send(body);
                            continue;
                        }
                        Request::Control { cmd, reply }
                    }
                    other => other,
                };
                if this
                    .update_in(cx, |this, window, cx| this.handle_request(req, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
        w._tasks.push(cx.spawn_in(window, async move |this, cx| {
            // The terminals come from the core's events (a snapshot, then each
            // change), not from listing them all every tick; machines, which
            // send no events, are asked now and then.
            let mut subscription = None;
            let mut subscribed_generation = u64::MAX;
            let mut event_lines = crate::core::EventLines::default();
            let mut known_machines = Value::Null;
            let (mut tick, mut relist) = (0u64, false);
            loop {
                let Ok((core, generation)) =
                    this.update(cx, |this, _| (this.core.clone(), this.core_generation))
                else {
                    break;
                };
                if generation != subscribed_generation {
                    drop(subscription.take());
                    event_lines = crate::core::EventLines::default();
                    subscribed_generation = generation;
                    let local_core = core.clone();
                    let (sub, result) = cx
                        .background_executor()
                        .spawn(async move {
                            let sub = local_core.subscribe().ok();
                            let result = crate::core::sync::round(
                                &local_core,
                                crate::core::sync::Work {
                                    machine: String::new(),
                                    version: 0,
                                    write: None,
                                },
                            );
                            (sub, result)
                        })
                        .await;
                    subscription = sub.map(|(channel, events, snapshot)| {
                        event_lines = crate::core::EventLines::new(&snapshot);
                        (channel, events)
                    });
                    (tick, relist) = (0, true);
                    if this
                        .update_in(cx, |this, window, cx| {
                            if generation != this.core_generation {
                                return;
                            }
                            this.documents
                                .entry(String::new())
                                .or_default()
                                .connection(true, None, None);
                            this.documents_updated(None, vec![result], window, cx);
                            this.sync_views(window, cx);
                        })
                        .is_err()
                    {
                        break;
                    }
                }
                let ask_machines = tick.is_multiple_of(5);
                tick += 1;
                let relisting = std::mem::take(&mut relist);
                let (sub, machines, refresh, listed, lines, machine_names) = cx
                    .background_executor()
                    .spawn(async move {
                        // The local stream forwards remote doc events too.
                        let mut sub = subscription;
                        let (mut refresh, mut terminals) = (false, relisting);
                        if sub.is_none()
                            && let Ok((channel, events, snapshot)) = core.subscribe()
                        {
                            event_lines = crate::core::EventLines::new(&snapshot);
                            sub = Some((channel, events));
                            (refresh, terminals) = (true, true);
                        }
                        let mut closed = false;
                        if let Some((channel, events)) = &sub {
                            while let Ok(event) = events.try_recv() {
                                if let crate::core::Stream::Data(bytes) = event {
                                    let pushed = event_lines.push(&bytes);
                                    refresh |= pushed.docs;
                                    terminals |= pushed.terminals;
                                    core.credit(*channel, bytes.len());
                                } else {
                                    (refresh, closed) = (true, true);
                                }
                            }
                        }
                        // A stream that ended is subscribed to again, with a fresh snapshot.
                        if closed {
                            sub = None;
                        }
                        let machines = if ask_machines || terminals {
                            core.call("machine.list", json!({})).ok()
                        } else {
                            None
                        };
                        let machines_changed =
                            machines.as_ref().is_some_and(|m| m != &known_machines);
                        if let Some(m) = &machines {
                            known_machines = m.clone();
                        }
                        let listed = (terminals || machines_changed)
                            .then(|| event_lines.live_for(&core.hello, &known_machines));
                        (sub, machines, refresh, listed, event_lines, known_machines)
                    })
                    .await;
                let watching = sub.is_some();
                subscription = sub;
                event_lines = lines;
                known_machines = machine_names;
                let (seen, resynced) = event_lines.take_seen();
                if this
                    .update_in(cx, |this, window, cx| {
                        if generation != this.core_generation {
                            return;
                        }
                        // Our seen writes the core has applied (or, after a fresh
                        // snapshot, can't tell): its labels decide again.
                        if resynced {
                            this.shared_activity.written_seen.clear();
                        } else {
                            this.shared_activity
                                .written_seen
                                .retain(|a, w| seen.get(a).is_none_or(|s| s < w));
                        }
                        this.documents_watching = watching;
                        if watching {
                            this.documents
                                .entry(String::new())
                                .or_default()
                                .connection(true, None, None);
                        }
                        let changed = this.documents_updated(machines, vec![], window, cx);
                        match listed {
                            Some(v) => this.terminals_listed(v, window, cx),
                            None => this.tend_terminals(false, window, cx),
                        }
                        if changed {
                            this.sync_views(window, cx);
                        }
                        this.fit_hidden_tabs(window, cx);
                        this.flush_documents(refresh, window, cx);
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
            }
        }));
        w._tasks.push(cx.spawn_in(window, async move |this, cx| {
        // Cores restart (upgrades, crashes) and their programs survive: keep
        // the panes, reconnect, reattach the same terminals.
        loop {
            let Ok(core) = this.update(cx, |this, _| this.core.clone()) else { break };
            core.closed().await;
            tracing::warn!("lost the core; reconnecting");
            let mut failures = 0u32;
            let notice = crate::platform::wsl::active().map(|_| mods::new_overlay_id());
            let fresh = loop {
                let (delay, message) = reconnect_wait(crate::platform::wsl::active(), failures);
                if failures == 3 && let (Some(message), Some(id)) = (message, notice.as_ref())
                    && this.update_in(cx, |this, window, cx| {
                        this.open_overlay(id.clone(), json!({"kind":"toast", "notification":{
                            "title":message, "body":"Herdr will reconnect automatically. Your last layout is kept.", "level":"warning"
                        }}), window, cx);
                    }).is_err() { return; }
                cx.background_executor().timer(delay).await;
                if let Ok(core) = cx.background_executor().spawn(async { Core::connect() }).await {
                    break core;
                }
                failures = failures.saturating_add(1);
            };
            if this.update_in(cx, |this, window, cx| {
                if let Some(id) = &notice { this.close_overlay(id, window, cx); }
                this.reconnected(fresh, cx);
            }).is_err() {
                break;
            }
        }
    }));
        w.sync_views(window, cx);
        w.restore_focus(window, cx);
        // The first time the app opens: the frame's welcome (it sets
        // "frame.welcomed" when you start or skip).
        cx.defer_in(window, |this, window, cx| {
            this.open_kept_windows(window, cx)
        });
        if mods::shared("frame.welcomed").is_none() {
            cx.defer_in(window, |this, window, cx| this.open_welcome(window, cx));
        }
        w
    }

    pub(in crate::window) fn open_welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A window over the live app (nothing dims), centered and movable:
        // each step changes what's behind it, and a click beside it doesn't end it.
        let spec = json!({ "mod": "frame-welcome", "kind": "window", "width": 660, "height": 600 });
        self.open_overlay(mods::new_overlay_id(), spec, window, cx);
    }

    pub(in crate::window) fn reconnected(&mut self, core: Arc<Core>, cx: &mut Context<Self>) {
        tracing::info!("reconnected to the core");
        self.core_generation += 1;
        self.terminal_changes.closing.clear();
        self.history.reset();
        self.closed.reset();
        self.documents_watching = false;
        for (machine, slot) in &mut self.documents {
            slot.available = false;
            slot.connected = machine.is_empty();
            slot.read_attempted = false;
            slot.pending = None;
            slot.blocked = false;
        }
        self.core = core.clone();
        self.publish_snapshot(cx);
        for t in self.terms.values() {
            t.view.update(cx, |v, cx| v.reattach(core.clone(), cx));
        }
        cx.notify();
    }
}
