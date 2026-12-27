use crate::layout::Axis;
use crate::model::{Model, Tab};
use crate::window::session::{history, launch::reopen};
use crate::window::{AppWindow, PendingTerminalChange, TerminalChange};
use gpui::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Default)]
pub(in crate::window) struct TerminalChanges {
    pub(in crate::window) changing: HashSet<String>,
    /// Closed terminals stay excluded until kill completes and a listing drops them.
    pub(in crate::window) closing: HashMap<String, bool>,
    pub(in crate::window) pending: std::collections::BTreeMap<String, PendingTerminalChange>,
}

fn legacy_terminal_core(
    address: &str,
    hello: &Value,
    documents: &BTreeMap<String, crate::core::sync::Slot>,
) -> bool {
    match address.split_once('/') {
        Some((machine, _)) => documents
            .get(machine)
            .is_some_and(|slot| slot.legacy_child_lifetime),
        None => crate::core::legacy_child_lifetime(&hello["version"]),
    }
}

fn kill_targets(
    mut doomed: Vec<String>,
    model: &Model,
    live: &crate::core::events::TerminalRecords,
    include_placed: bool,
    walk: impl Fn(&str) -> bool,
) -> Vec<String> {
    let children = super::children_by_parent(live);
    let mut visited: HashSet<_> = doomed
        .iter()
        .filter_map(|addr| live.get_key_value(addr).map(|(key, _)| key.as_str()))
        .collect();
    let mut i = 0;
    while i < doomed.len() {
        let parent = &doomed[i];
        i += 1;
        if !walk(parent) {
            continue;
        }
        for &addr in children.get(parent.as_str()).into_iter().flatten() {
            if visited.insert(addr)
                && walk(addr)
                && (include_placed
                    || (model.terminal_location(addr).is_none()
                        && live[addr]
                            .pointer("/labels/herdr.space")
                            .and_then(Value::as_str)
                            .is_none_or(str::is_empty)))
            {
                doomed.push(addr.to_owned());
            }
        }
    }
    doomed
}

impl AppWindow {
    /// Gives a running terminal without a pane (a sub-agent, say) one in the
    /// shown space and focuses it; already in a pane: focuses that.
    pub(in crate::window) fn keep_terminal(
        &mut self,
        addr: &str,
        place: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        if let Some(p) = self.model.pane_of(addr) {
            self.model.focus_pane(&p);
            return Ok(json!({ "pane": p }));
        }
        if !self.inventory.live.contains_key(addr) {
            return Err(format!("no running terminal {addr:?}"));
        }
        if self.terminal_changes.changing.contains(addr) {
            return Err("This terminal already has a pane change in progress.".into());
        }
        let space = self
            .model
            .active_space()
            .map(|p| p.id.clone())
            .ok_or("no space to keep it in")?;
        let machine = self.machine_of(&space);
        if addr.split_once('/').map(|(m, _)| m) != machine.as_deref() {
            return Err("A terminal's pane must stay on its own machine.".into());
        }
        self.require_document(machine.as_deref())?;
        let target = matches!(place, "right" | "down")
            .then(|| self.model.focused_pane())
            .flatten();
        let ctx = target
            .as_deref()
            .and_then(|p| self.model.tab_of(p))
            .map(|t| t.id.clone())
            .unwrap_or_else(|| crate::model::fresh_id("tb", machine.as_deref()));
        let pane = crate::model::fresh_id("p", machine.as_deref());
        let name = self
            .inventory
            .live
            .get(addr)
            .and_then(|r| r["name"].as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                self.model
                    .agent(addr)
                    .and_then(|a| a.app.as_deref())
                    .map(crate::workspace::programs::name)
            })
            .unwrap_or_else(|| addr.to_owned());
        let (address, place) = (addr.to_owned(), place.to_owned());
        let reply = json!({"pending":true,"terminal":addr,"pane":pane,"tab":ctx});
        self.start_terminal_change(
            address,
            TerminalChange::Keep {
                space,
                tab: ctx,
                pane,
                name,
                target,
                axis: if place == "right" {
                    Axis::Row
                } else {
                    Axis::Column
                },
            },
            window,
            cx,
        );
        Ok(reply)
    }

    /// Parking changes labels/keep in the background; only a successful reply removes the pane.
    pub(in crate::window) fn park_terminal(
        &mut self,
        addr: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        self.require_document(addr.split_once('/').map(|(m, _)| m))?;
        if self.terminal_changes.changing.contains(addr) {
            return Err("This terminal already has a pane change in progress.".into());
        }
        self.start_terminal_change(addr.to_owned(), TerminalChange::Park, window, cx);
        Ok(json!({"pending":true,"terminal":addr}))
    }

    pub(in crate::window) fn start_terminal_change(
        &mut self,
        address: String,
        change: TerminalChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let machine = address.split_once('/').map(|(m, _)| m);
        let (keep, labels) = match &change {
            TerminalChange::Keep { space, tab, .. } => (
                true,
                json!({
                    "herdr.space":crate::model::local_id(space, machine), "herdr.tab":crate::model::local_id(tab, machine),
                }),
            ),
            TerminalChange::Park => (false, json!({"herdr.space":"","herdr.tab":""})),
            TerminalChange::Undo { layout, .. } => {
                let keep = !layout.placement.as_ref().unwrap().park;
                let labels = if keep {
                    json!({"herdr.space":crate::model::local_id(&layout.space, machine), "herdr.tab":crate::model::local_id(&layout.tab, machine)})
                } else {
                    json!({"herdr.space":"","herdr.tab":""})
                };
                (keep, labels)
            }
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.terminal_changes.changing.insert(address.clone());
        let guard = match &change {
            TerminalChange::Undo { layout, .. } => Some(layout.clone()),
            _ => None,
        };
        self.terminal_changes
            .pending
            .insert(address.clone(), PendingTerminalChange { change, reply: rx });
        let core = self.core.clone();
        let addr = address.clone();
        // The drain must not need the foreground continuation to start this work.
        let job = cx.background_executor().spawn(async move {
            let result = (|| {
                if let Some(layout) = guard {
                    let record = core.call("terminal.get", json!({"terminal":addr}))?;
                    anyhow::ensure!(layout.matches_core(&record), history::STALE);
                }
                core.call("terminal.label", json!({"terminal":addr,"labels":labels}))?;
                core.call("terminal.keep", json!({"terminal":addr,"keep":keep}))?;
                anyhow::Ok(())
            })()
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(result);
        });
        cx.spawn_in(window, async move |this, cx| {
            job.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.draining {
                    return;
                }
                let Some(pending) = this.terminal_changes.pending.remove(&address) else {
                    return;
                };
                let result = pending
                    .reply
                    .try_recv()
                    .unwrap_or_else(|e| Err(format!("terminal change reply missing: {e}")));
                this.apply_terminal_change(address, pending.change, result, window, cx);
            });
        })
        .detach();
    }

    pub(in crate::window) fn apply_terminal_change(
        &mut self,
        address: String,
        change: TerminalChange,
        result: Result<(), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.terminal_changes.changing.remove(&address);
        if let Err(error) = result {
            tracing::error!("terminal change for {address} failed: {error}");
            if !self.draining {
                self.info_notice("Could not change terminal pane", &error, window, cx);
            }
            return;
        }
        let before = match &change {
            TerminalChange::Keep { space, .. } => self
                .model
                .space(space)
                .cloned()
                .map(|s| ("terminal.keep", s)),
            TerminalChange::Park => self
                .model
                .pane_of(&address)
                .and_then(|p| self.model.space_of(&p))
                .cloned()
                .map(|s| ("terminal.park", s)),
            TerminalChange::Undo { .. } => None,
        };
        match change {
            TerminalChange::Undo { entry, layout } => {
                if self.history.get(entry).is_err()
                    || self.require_document(layout.machine.as_deref()).is_err()
                    || self.inventory.live.get(&address).is_none_or(|r| {
                        r["state"] != "live"
                            || r["created_ms"].as_u64()
                                != layout.placement.as_ref().and_then(|p| p.created)
                    })
                    || self.terminal_changes.closing.contains_key(&address)
                    || layout.restore(&mut self.model).is_err()
                {
                    if !self.draining {
                        self.info_notice(
                            "Core placement changed; local layout changed meanwhile",
                            history::STALE,
                            window,
                            cx,
                        );
                    }
                    return;
                }
                self.history.done(entry);
            }
            TerminalChange::Keep {
                space,
                tab,
                pane,
                name,
                target,
                axis,
            } => {
                if !self.inventory.live.contains_key(&address) {
                    return;
                }
                if self.model.space(&space).is_none() {
                    if let Err(error) = self.park_terminal(&address, window, cx) {
                        tracing::error!("cannot undo pane placement into closed space: {error}");
                    }
                    return;
                }
                if self.model.pane_of(&address).is_none() {
                    let destination = target
                        .filter(|p| self.model.tab_of(p).is_some_and(|t| t.id == tab))
                        .or_else(|| {
                            self.model
                                .tab(&tab)
                                .and_then(|t| t.root.panes().first().map(|p| p.id.clone()))
                        });
                    if let Some(target) = destination {
                        self.model.split(&target, axis, &pane, &address);
                    } else {
                        self.model
                            .add_tab(&space, Tab::new(&tab, &name, &pane, &address));
                    }
                }
                if let Some(pane) = self.model.pane_of(&address) {
                    self.model.focus_pane(&pane);
                }
            }
            TerminalChange::Park => {
                if let Some(pane) = self.model.pane_of(&address) {
                    self.model.remove_pane(&pane);
                }
            }
        }
        if let Some((action, old)) = before {
            self.history.record(
                action,
                old,
                &self.model,
                Some(&address),
                &self.inventory.live,
            );
        }
        if !self.draining {
            self.sync_views(window, cx);
            self.flush_documents(false, window, cx);
        }
    }

    pub(in crate::window) fn kill_tree(
        &mut self,
        address: &str,
        include_placed: bool,
        review: Option<&Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let mut doomed = kill_targets(
            vec![address.to_owned()],
            &self.model,
            &self.inventory.live,
            include_placed,
            |_| true,
        );
        if let Some(confirmed) = review {
            // Bind the dialog to the selected address and the reviewed tree, not
            // the focused pane or the order of Core's next terminal snapshot.
            let targets = doomed.iter().collect::<BTreeSet<_>>();
            let scope = json!([address, include_placed, targets]);
            if confirmed != &scope {
                if confirmed.is_array() {
                    return Err("Close target changed. Review it again.".into());
                }
                let record = &self.inventory.live[address];
                let mut detail = address.to_owned();
                if let Some(name) = record["labels"][Self::AGENT_NAME_LABEL]
                    .as_str()
                    .or_else(|| record["name"].as_str())
                    .filter(|s| !s.is_empty())
                {
                    detail.push_str(&format!(" · {name}"));
                }
                detail.push_str(&format!("\nTerminals to end: {}", targets.len()));
                if include_placed {
                    detail.push_str("\nIncludes descendants in other panes and tabs.");
                }
                self.confirm(
                "Close agent?",
                &detail,
                "terminal.kill",
                json!({"terminal": address, "include_placed": include_placed, "confirmed": scope}),
                window,
                cx,
            );
                return Ok(());
            }
        }
        if include_placed {
            // End descendants before their parents so Core doesn't end them first.
            doomed.reverse();
        }
        let closed = review.and_then(|_| self.closed_agent(address));
        self.kill_terminals(doomed, closed, cx);
        Ok(())
    }

    pub(in crate::window) fn close_terminals(
        &mut self,
        addresses: Vec<String>,
        closed: Option<reopen::Entry>,
        cx: &mut Context<Self>,
    ) {
        let legacy =
            |address: &str| legacy_terminal_core(address, &self.core.hello, &self.documents);
        let doomed = kill_targets(addresses, &self.model, &self.inventory.live, false, legacy);
        self.kill_terminals(doomed, closed, cx);
    }

    pub(in crate::window) fn kill_terminals(
        &mut self,
        addresses: Vec<String>,
        closed: Option<reopen::Entry>,
        cx: &mut Context<Self>,
    ) {
        self.terminal_changes
            .closing
            .extend(addresses.iter().cloned().map(|a| (a, false)));
        // Off the UI thread: a kill waits for the program to go, and for slow machines.
        let core = self.core.clone();
        let generation = self.core_generation;
        cx.spawn(async move |this, cx| {
            // Exit cleanup can remove or replace a checkout. Take the baseline
            // before the first kill, never after it. Failure only skips history.
            let mut closed = match closed {
                Some(entry) => {
                    cx.background_executor()
                        .spawn(async move { entry.snapshot() })
                        .await
                }
                None => None,
            };
            for address in addresses {
                let core = core.clone();
                let addr = address.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move { core.kill(&addr) })
                    .await;
                if result.is_err() {
                    closed = None;
                }
                let _ = this.update(cx, |this, _| {
                    if generation != this.core_generation {
                        return;
                    }
                    if result.is_ok() {
                        this.history.push(
                            format!("Terminal ended · {address} · cannot restore process"),
                            None,
                        );
                    }
                    if result.is_ok() && this.inventory.live.contains_key(&address) {
                        // The live snapshot may still predate the kill's reply.
                        this.terminal_changes.closing.insert(address, true);
                    } else {
                        this.terminal_changes.closing.remove(&address);
                    }
                });
            }
            if let Some(entry) = closed {
                let _ = this.update(cx, |this, _| {
                    if generation == this.core_generation {
                        this.closed.remember(entry);
                    }
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn close_only_walks_hidden_children_on_older_cores() {
        use super::{kill_targets, legacy_terminal_core};
        use crate::model::{Model, Tab};
        use serde_json::json;

        let mut model = Model::default();
        model.add_space("s", "", "", Tab::new("tab", "", "pane", "old/t4"));
        let live = [
            ("t2", json!({"parent": "t1", "die_with_parent": false})),
            (
                "old/t2",
                json!({"parent": "old/t1", "die_with_parent": false}),
            ),
            ("old/t3", json!({"parent": "old/t2"})),
            ("old/t4", json!({"parent": "old/t1"})),
            ("old/t5", json!({"parent": "old/t4"})),
            (
                "old/t6",
                json!({"parent": "old/t1", "labels": {"herdr.space": "other"}}),
            ),
            (
                "new/t2",
                json!({"parent": "new/t1", "die_with_parent": false}),
            ),
            (
                "new/t3",
                json!({"parent": "old/t1", "die_with_parent": false}),
            ),
        ]
        .into_iter()
        .map(|(address, record)| (address.to_owned(), record))
        .collect();
        let documents = [("old", "0.1.11"), ("new", "0.1.13")]
            .into_iter()
            .map(|(name, version)| {
                let mut slot = crate::core::sync::Slot::default();
                slot.legacy_child_lifetime = crate::core::legacy_child_lifetime(&json!(version));
                (name.to_owned(), slot)
            })
            .collect();
        let close = |version| {
            let hello = json!({"version": version});
            let roots = ["t1", "old/t1", "new/t1"].map(str::to_owned).to_vec();
            let mut targets = kill_targets(roots, &model, &live, false, |address| {
                legacy_terminal_core(address, &hello, &documents)
            });
            targets.sort();
            targets
        };
        assert_eq!(
            close("hc 0.1.12"),
            ["new/t1", "old/t1", "old/t2", "old/t3", "t1", "t2"]
        );
        assert_eq!(
            close("hc 0.1.13"),
            ["new/t1", "old/t1", "old/t2", "old/t3", "t1"]
        );
        let mut tree = kill_targets(vec!["old/t1".into()], &model, &live, true, |_| true);
        tree.sort();
        assert_eq!(
            tree,
            [
                "new/t3", "old/t1", "old/t2", "old/t3", "old/t4", "old/t5", "old/t6"
            ]
        );
    }
}
