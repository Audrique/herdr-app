use crate::mods;
use crate::window::{AppWindow, QUITTING};
use gpui::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::{Duration, Instant};

impl AppWindow {
    pub(in crate::window) fn flush_documents(
        &mut self,
        refresh: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.draining || !self.documents_watching {
            return;
        }
        let generation = self.core_generation;
        for (machine, slot) in &mut self.documents {
            slot.dirty |= refresh;
            if !slot.ready() {
                continue;
            }
            let doc = crate::mirror::Document::capture(
                &self.model,
                (!machine.is_empty()).then_some(machine.as_str()),
            );
            let write = (self.dividers.drag.is_none()
                && slot.available
                && slot.document.as_ref() != Some(&doc))
            .then_some(doc);
            if write.is_none() && slot.available && !slot.dirty {
                continue;
            }
            let (tx, rx) = std::sync::mpsc::channel();
            slot.pending = Some(rx);
            slot.dirty = false;
            let work = crate::core::sync::Work {
                machine: machine.clone(),
                version: slot.version,
                write,
            };
            let core = self.core.clone();
            // Quit can block the foreground before the continuation gets a turn.
            let job = cx.background_executor().spawn(async move {
                let (machine, outcome) = crate::core::sync::round(&core, work);
                let _ = tx.send(outcome);
                machine
            });
            cx.spawn_in(window, async move |this, cx| {
                let machine = job.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    if generation != this.core_generation || this.draining {
                        return;
                    }
                    let result = this
                        .documents
                        .get_mut(&machine)
                        .and_then(|s| s.pending.take())
                        .and_then(|rx| rx.try_recv().ok());
                    if let Some(result) = result
                        && this.documents_updated(None, vec![(machine, result)], window, cx)
                    {
                        this.sync_views(window, cx);
                    }
                });
            })
            .detach();
        }
    }

    pub(in crate::window) fn layout_notice(
        &mut self,
        title: &str,
        body: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let spec =
            json!({"kind":"toast", "notification":{"title":title,"body":body,"level":"info"}});
        self.open_overlay(mods::new_overlay_id(), spec, window, cx);
    }

    /// Finish the accepted edit and any newer projection before the window goes.
    pub fn drain_documents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.draining {
            return;
        }
        self.save_layout_changes();
        self.draining = true;
        QUITTING.store(true, std::sync::atomic::Ordering::SeqCst);
        while let Some(address) = self.terminal_changes.pending.keys().next().cloned() {
            let pending = self.terminal_changes.pending.remove(&address).unwrap();
            let timeout = Duration::from_secs(if address.contains('/') { 2 } else { 10 });
            let result = pending.reply.recv_timeout(timeout).unwrap_or_else(|e| {
                Err(format!("terminal change did not finish before quit: {e}"))
            });
            self.apply_terminal_change(address, pending.change, result, window, cx);
        }
        let machines = self.documents.keys().cloned().collect::<Vec<_>>();
        for machine in machines {
            let timeout = Duration::from_secs(if machine.is_empty() { 10 } else { 2 });
            let deadline = Instant::now() + timeout;
            let pending = self
                .documents
                .get_mut(&machine)
                .and_then(|s| s.pending.take());
            if let Some(pending) = pending {
                match pending.recv_timeout(timeout) {
                    Ok(result) => {
                        self.documents_updated(None, vec![(machine.clone(), result)], window, cx);
                    }
                    Err(e) => {
                        tracing::error!(
                            "layout on {machine:?} could not finish saving before quit: {e}"
                        );
                        continue;
                    }
                }
            }
            let slot = &self.documents[&machine];
            let doc = crate::mirror::Document::capture(
                &self.model,
                (!machine.is_empty()).then_some(machine.as_str()),
            );
            if slot.document.as_ref() == Some(&doc) {
                continue;
            }
            if !slot.available {
                tracing::error!(
                    "layout on {machine:?} could not save before quit: {}",
                    slot.error.as_deref().unwrap_or("machine unavailable")
                );
                continue;
            }
            let work = crate::core::sync::Work {
                machine: machine.clone(),
                version: slot.version,
                write: Some(doc),
            };
            let result = crate::core::sync::round_timeout(
                &self.core,
                work,
                deadline.saturating_duration_since(Instant::now()),
            );
            self.documents_updated(None, vec![result], window, cx);
        }
        self.save_view();
    }

    pub(in crate::window) fn documents_updated(
        &mut self,
        machines: Option<Value>,
        results: Vec<(String, crate::core::sync::Outcome)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use crate::core::sync::Outcome;
        let mut changed = false;
        // The listing every 500 ms brings the machines alone: redraw only when
        // one's state moved, or the whole window draws twice a second for nothing.
        let shown = |d: &std::collections::BTreeMap<String, crate::core::sync::Slot>| {
            d.iter()
                .map(|(m, s)| {
                    (
                        m.clone(),
                        s.connected,
                        s.available,
                        s.blocked,
                        s.error.clone(),
                        s.layout(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let (listing, was) = (results.is_empty(), shown(&self.documents));
        for (machine, result) in results {
            let Some(slot) = self.documents.get_mut(&machine) else {
                continue;
            };
            let first = slot.document.is_none();
            slot.read_attempted = true;
            let (document, version, replace, conflict) = match result {
                Outcome::Read(d, v) => {
                    let replace = !slot.available || slot.version != v || slot.document.is_none();
                    let projection = crate::mirror::Document::capture(
                        &self.model,
                        (!machine.is_empty()).then_some(machine.as_str()),
                    );
                    let unsent = slot.document.as_ref().is_some_and(|old| old != &projection);
                    let conflict = replace && unsent && projection != d;
                    (d, v, replace, conflict)
                }
                Outcome::Written(d, v) => (d, v, false, false),
                Outcome::Conflict(d, v) => {
                    let projection = crate::mirror::Document::capture(
                        &self.model,
                        (!machine.is_empty()).then_some(machine.as_str()),
                    );
                    let conflict = projection != d;
                    (d, v, true, conflict)
                }
                error @ (Outcome::Unavailable(_)
                | Outcome::Undecodable(_)
                | Outcome::Blocked(_)) => {
                    let blocked = !matches!(&error, Outcome::Unavailable(_));
                    let error = match error {
                        Outcome::Unavailable(e) | Outcome::Undecodable(e) | Outcome::Blocked(e) => {
                            e
                        }
                        _ => unreachable!(),
                    };
                    let notify =
                        slot.connected && blocked && slot.notified_error.as_ref() != Some(&error);
                    slot.available = false;
                    slot.blocked = blocked;
                    if slot.connected || slot.error.is_none() {
                        slot.error = Some(error.clone());
                    }
                    if notify {
                        tracing::warn!("layout on {machine:?} unavailable: {error}");
                        slot.notified_error = Some(error.clone());
                        self.layout_notice(
                            "Layout unavailable",
                            &format!(
                                "{}: {error}",
                                if machine.is_empty() {
                                    "This machine"
                                } else {
                                    &machine
                                }
                            ),
                            window,
                            cx,
                        );
                    }
                    continue;
                }
            };
            slot.version = version;
            slot.available = slot.connected;
            slot.blocked = false;
            if slot.connected {
                slot.error = None;
                slot.notified_error = None;
            }
            slot.document = Some(document.clone());
            if replace {
                let on = (!machine.is_empty()).then_some(machine.as_str());
                document.replace(&mut self.model, on);
                if first && let Some(view) = &self.initial_view {
                    view.apply_machine(&mut self.model, on);
                }
                changed = true;
            }
            if conflict {
                self.layout_notice(
                    "Layout changed elsewhere",
                    "The other screen's layout is shown.",
                    window,
                    cx,
                );
            }
        }
        if let Some(machines) = machines {
            // Temporary machines are agents' short-lived sandboxes: the app leaves them out.
            let kept = || {
                machines["machines"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|m| m["temporary"] != true)
            };
            let states = kept()
                .filter_map(|m| Some((m["name"].as_str()?, m["state"].as_str()?)))
                .collect::<HashMap<_, _>>();
            for machine in kept() {
                let Some(name) = machine["name"].as_str() else {
                    continue;
                };
                let state = machine["state"].as_str().unwrap_or("unavailable");
                let reason = (state != "connected").then(|| {
                    machine["why"]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| match state {
                            "needs_update" => {
                                format!("{name} needs a core update; run hc machine update {name}")
                            }
                            "needs_login" => {
                                format!("{name} needs login; run hc machine login {name}")
                            }
                            _ => format!("{name} is {state}"),
                        })
                });
                let slot = self.documents.entry(name.to_owned()).or_default();
                slot.connection(state == "connected", machine["since_ms"].as_u64(), reason);
                slot.legacy_child_lifetime =
                    crate::core::legacy_child_lifetime(&machine["version"]);
            }
            if self.model.spaces.iter().any(|s| {
                s.machine
                    .as_deref()
                    .is_some_and(|m| !states.contains_key(m))
            }) {
                let mut view = crate::mirror::View::capture(&self.model);
                if let Some(saved) = &self.initial_view {
                    view.preserve_unloaded(saved, |m| {
                        self.documents
                            .get(m.unwrap_or(""))
                            .is_some_and(|s| s.document.is_some())
                    });
                }
                self.initial_view = Some(view);
            }
            self.documents
                .retain(|m, _| m.is_empty() || states.contains_key(m.as_str()));
            let before = self.model.spaces.len();
            self.model
                .spaces
                .retain(|s| s.machine.as_deref().is_none_or(|m| states.contains_key(m)));
            changed |= before != self.model.spaces.len();
        }
        if !listing || changed || shown(&self.documents) != was {
            self.publish_snapshot(cx);
            cx.notify();
        }
        changed
    }
}
