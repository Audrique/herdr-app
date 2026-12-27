mod adoption;
mod changes;
mod folders;
mod inventory;

pub(in crate::window) use inventory::{Inventory, children_by_parent, program};

pub(in crate::window) use changes::TerminalChanges;
pub(in crate::window) use folders::Directories;

use crate::layout::Node;
use crate::mods;
use crate::terminal::{PaneContext, TerminalView};
use crate::window::{AppWindow, SWAP};
use gpui::*;
use serde_json::{Value, json};
use std::time::Duration;

fn launch_failure(record: &Value, output: &str) -> Option<String> {
    let code = record["exit_code"].as_i64().filter(|c| *c != 0)?;
    let elapsed = record["finished_ms"]
        .as_u64()?
        .checked_sub(record["created_ms"].as_u64()?)?;
    if record["reason"].as_str() != Some("exited") || elapsed > 2000 {
        return None;
    }
    let lines = output
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>();
    let tail = lines[lines.len().saturating_sub(5)..].join("\n");
    Some(if tail.is_empty() {
        format!("Exit code {code}")
    } else {
        format!("Exit code {code}\n{tail}")
    })
}

impl AppWindow {
    pub(in crate::window) fn refresh_pane_context(
        &self,
        view: &Entity<TerminalView>,
        addr: &str,
        cx: &mut Context<Self>,
    ) {
        let cwd = self
            .directories
            .cwds
            .get(addr)
            .map(std::path::PathBuf::from);
        let record = self.inventory.live.get(addr);
        let to_program = record
            .and_then(|r| r.pointer("/labels/herdr.right-click"))
            .and_then(Value::as_str)
            == Some("program");
        view.update(cx, |v, _| {
            v.pane = PaneContext {
                cwd,
                link_handlers: self.links.active.clone(),
                keyboard: self.whistle.keyboard.clone(),
                terminals: self.inventory.live.clone(),
                right_click_to_program: to_program,
            };
        });
    }

    pub(in crate::window) fn terminals_listed(
        &mut self,
        v: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = self.inventory.replace(v);
        self.history.observe(&self.inventory.live);
        self.terminal_changes
            .closing
            .retain(|addr, completed| !*completed || self.inventory.live.contains_key(addr));
        // A new sub-agent changes only this list; mods that show teams need to redraw.
        let terminals_changed = mods::publish_terminals(list);
        self.tend_terminals(true, window, cx);
        if terminals_changed {
            self.refresh_snapshot_mods(cx);
        }
    }

    /// Every tick, with or without news from the core: where the terminals go
    /// (a layout that arrived late can place one now), what they mean now (a
    /// finished agent you're looking at is no longer news), their folders, their
    /// streams. `listed`: the list itself changed.
    pub(in crate::window) fn tend_terminals(
        &mut self,
        listed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Place newly labeled terminals first: one that is blocked on its first
        // listing is ours, and must ring.
        let mut changed = self.reconcile(window, cx);
        let watching = self.watched_addresses();
        let mut alerts = Vec::new();
        for (addr, record) in self.inventory.live.iter() {
            let looking = watching.contains(addr);
            let report = inventory::agent_report(
                record,
                self.shared_activity.written_seen.get(addr).copied(),
            );
            let update = self.model.observe_agent(addr, report, looking);
            changed |= update.changed;
            if let Some(alert) = update.alert {
                alerts.push((addr.clone(), alert, looking));
            }
        }
        self.shared_activity
            .written_seen
            .retain(|a, _| self.inventory.live.contains_key(a));
        changed |= self.share_seen(watching, cx);
        // Changes already made before Herdr started aren't news.
        if self.inventory.listed_once {
            for (addr, alert, looking) in alerts {
                self.alert(&addr, alert, looking, window, cx);
            }
        }
        self.track_folders(cx);
        for t in self.terms.values() {
            if self
                .inventory
                .live
                .get(&t.address)
                .is_some_and(|r| r["pid"].as_u64().is_some())
            {
                t.view
                    .update(cx, |v, cx| v.reattach_if_needed(self.core.clone(), cx));
            }
            self.refresh_pane_context(&t.view, &t.address, cx);
        }
        self.inventory.listed_once = true;
        if changed {
            self.sync_views(window, cx);
        } else if listed {
            self.publish_snapshot(cx);
        }
    }

    pub(in crate::window) fn terminal_ended(
        &mut self,
        block: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = block.strip_suffix(SWAP) {
            self.swapped.remove(pane);
            self.focused_pane = None;
            return self.sync_views(window, cx);
        }
        if let Some(address) = self.model.address_of(block) {
            self.notify_launch_failure(&address, window, cx);
        }
        if let Some(o) = self
            .overlays
            .iter()
            .find(|o| o.layout.as_ref().is_some_and(|l| l.find(block).is_some()))
        {
            let id = o.id.clone();
            return self.close_overlay(&id, window, cx);
        }
        // How its stream ended, for `reconcile` (`hc run --rm` leaves no record).
        if let Some(t) = self.terms.get(block)
            && let Some(why) = t.view.read(cx).ended.clone()
        {
            // The program ended on its own (or was killed): its pane goes now. A
            // stream that just broke (the core died) says neither.
            let closed = matches!(why.as_str(), "exited" | "killed" | "finished");
            if closed
                && self.chrome.find(block).and_then(Node::terminal) == Some(t.address.as_str())
            {
                self.chrome_mut().remove_slot(block);
                return self.sync_views(window, cx);
            }
            if closed && self.model.address_of(block).as_deref() == Some(t.address.as_str()) {
                self.model.remove_pane(block);
                self.sync_views(window, cx)
            }
        }
        // Otherwise the next listing checks closure; core owns lost terminals.
    }

    fn notify_launch_failure(
        &mut self,
        address: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.inventory.born.borrow_mut().remove(address).is_none() {
            return;
        }
        let core = self.core.clone();
        let address = address.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let failure = cx
                .background_executor()
                .spawn(async move {
                    let record = core
                        .call("terminal.get", json!({"terminal": address}))
                        .ok()?;
                    launch_failure(&record, "")?;
                    let output = core
                        .call("terminal.read", json!({"terminal": address, "lines": 5}))
                        .unwrap_or(Value::Null);
                    launch_failure(&record, output["text"].as_str().unwrap_or_default())
                })
                .await;
            if let Some(body) = failure {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.error_notice("Terminal failed to start", &body, window, cx);
                });
            }
        })
        .detach();
    }

    /// Ask only whether a missing terminal is closed. Core owns restarting it.
    pub(in crate::window) fn check_closed(
        &mut self,
        missing: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inventory.checking_closed = true;
        let core = self.core.clone();
        let generation = self.core_generation;
        cx.spawn_in(window, async move |this, cx| {
            let checked = cx
                .background_executor()
                .spawn(async move {
                    missing
                        .into_iter()
                        .map(|(pane, addr)| {
                            let result = core.call("terminal.get", json!({"terminal":addr}));
                            (pane, addr, result)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.checked_closed(generation, checked, window, cx)
            });
        })
        .detach();
    }

    pub(in crate::window) fn checked_closed(
        &mut self,
        generation: u64,
        checked: Vec<(String, String, anyhow::Result<Value>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inventory.checking_closed = false;
        if generation != self.core_generation {
            return;
        }
        let mut changed = false;
        for (pane, addr, result) in checked {
            if self.chrome.find(&pane).and_then(Node::terminal) == Some(addr.as_str()) {
                // A failed lookup is not evidence the program exited.
                if result.as_ref().is_ok_and(|v| v["state"] == "finished") {
                    self.chrome_mut().remove_slot(&pane);
                    changed = true;
                }
            } else if self.model.address_of(&pane).as_deref() == Some(&addr) {
                let closed = match result {
                    Ok(v) => matches!(v["reason"].as_str(), Some("exited" | "killed")),
                    Err(e) => crate::core::error_kind(&e) == Some("not_found"),
                };
                if closed {
                    self.notify_launch_failure(&addr, window, cx);
                    self.model.remove_pane(&pane);
                    changed = true;
                }
            }
        }
        if changed {
            self.sync_views(window, cx);
        }
    }

    pub(in crate::window) fn just_born(&self, addr: &str) -> bool {
        let mut born = self.inventory.born.borrow_mut();
        // Keep launch facts until hidden panes have passed through `check_closed`.
        born.retain(|_, t| t.elapsed() < Duration::from_secs(30));
        born.get(addr)
            .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn early_launch_failures_show_exit_code_and_last_output_lines() {
        let mut record = serde_json::json!({"reason":"exited", "exit_code":127, "created_ms":1000, "finished_ms":3000});
        assert_eq!(
            super::launch_failure(&record, "old\none\ntwo\nthree\nfour\nfive\n\n").as_deref(),
            Some("Exit code 127\none\ntwo\nthree\nfour\nfive")
        );
        assert_eq!(
            super::launch_failure(&record, "").as_deref(),
            Some("Exit code 127")
        );
        record["exit_code"] = 0.into();
        assert!(super::launch_failure(&record, "").is_none());
        record["exit_code"] = 1.into();
        record["finished_ms"] = 3001.into();
        assert!(super::launch_failure(&record, "").is_none());
        record["finished_ms"] = 999.into();
        assert!(super::launch_failure(&record, "").is_none());
        record["finished_ms"] = 2000.into();
        record["reason"] = "killed".into();
        assert!(super::launch_failure(&record, "").is_none());
        assert!(super::launch_failure(&serde_json::Value::Null, "").is_none());
    }
}
