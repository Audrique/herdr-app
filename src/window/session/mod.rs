pub(in crate::window) mod adoption;
pub(in crate::window) mod changes;
mod connection;
mod documents;
pub(in crate::window) mod folders;
pub(in crate::window) mod history;
pub(in crate::window) mod launch;
pub(in crate::window) mod project;
pub(in crate::window) mod reopen;
pub(in crate::window) mod terminals;
pub(in crate::window) mod undo;

use crate::layout::Content;
use crate::model::Model;
use crate::window::{AppWindow, MountedTerminal, SWAP, home};
use crate::{model, mods};
use gpui::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(in crate::window) struct AgentActivity {
    /// The `where` label last written per terminal address.
    pub(in crate::window) written_where: HashMap<String, String>,
    /// `herdr.seen` turns written but not yet back from the core.
    pub(in crate::window) written_seen: HashMap<String, u64>,
    /// Agents the person is looking at, and the turn they were shared as seen at.
    pub(in crate::window) looked: HashMap<String, u64>,
}

impl AppWindow {
    pub(in crate::window) fn shows_tab(&self) -> bool {
        self.shown_chrome()
            .visible_blocks()
            .iter()
            .any(|n| matches!(n.content(), Some(Content::Tab { .. })))
    }

    pub(in crate::window) fn agent_block(&self) -> Option<String> {
        self.shown_chrome()
            .visible_blocks()
            .iter()
            .find(|n| matches!(n.content(), Some(Content::Agent { .. })))
            .map(|n| n.id.clone())
    }

    pub(in crate::window) fn shows_agent(&self) -> bool {
        self.agent_block().is_some()
    }

    /// The mod listing agents chooses navigation order; model order is the fallback.
    pub(in crate::window) fn agent_order(&self) -> Vec<String> {
        let m = &self.model;
        mods::agent_order(
            m.all_addresses()
                .into_iter()
                .filter(|a| m.status(a).is_some())
                .collect(),
        )
    }

    /// The agent an agent block shows: the chosen one while it lives, else the
    /// focused pane if it's an agent, else the first agent.
    pub(in crate::window) fn shown_agent(&self) -> Option<String> {
        let focused = self
            .model
            .focused_pane()
            .and_then(|p| self.model.address_of(&p));
        self.agent
            .clone()
            .filter(|a| self.inventory.live.contains_key(a))
            .or_else(|| focused.filter(|a| self.model.status(a).is_some()))
            .or_else(|| self.agent_order().into_iter().next())
    }

    /// The terminal view showing `addr` in an agent block: its pane's, or the block's own.
    pub(in crate::window) fn agent_view(
        &self,
        block: &str,
        addr: &str,
    ) -> Option<&MountedTerminal> {
        self.model
            .pane_of(addr)
            .and_then(|p| self.terms.get(&p))
            .or_else(|| self.terms.get(block).filter(|t| t.address == addr))
    }

    /// Makes `addr` the shown agent; a pane showing it also becomes the focused pane.
    pub(in crate::window) fn focus_agent(&mut self, addr: &str) {
        if let Some(p) = self.model.pane_of(addr) {
            self.model.focus_pane(&p);
        }
        self.focused_pane = None;
        self.agent = Some(addr.to_owned());
    }

    /// The parent chain's top: the agent a sub-agent belongs to in the agent order.
    pub(in crate::window) fn root_agent(&self, addr: &str) -> String {
        let mut cur = addr.to_owned();
        for _ in 0..32 {
            let parent = self
                .inventory
                .live
                .get(&cur)
                .and_then(|r| r.get("parent"))
                .and_then(Value::as_str);
            match parent {
                Some(p) if self.inventory.live.contains_key(p) => cur = p.to_owned(),
                _ => break,
            }
        }
        cur
    }

    /// Shares what the person looks at as `herdr.seen` (docs/labels.md): an
    /// agent on screen in the active window, once per turn while it stays
    /// there, so a phone marking it unread isn't undone by a screen nobody
    /// watches. Only ever raises it. True when a status changed.
    pub(in crate::window) fn share_seen(&mut self, cx: &mut Context<Self>) -> bool {
        let looking: HashSet<String> = if self.window_active {
            self.visible_addresses().into_iter().collect()
        } else {
            HashSet::new()
        };
        self.shared_activity
            .looked
            .retain(|a, _| looking.contains(a));
        let mut changed = false;
        for addr in looking {
            let Some(a) = self.model.agents.get(&addr) else {
                continue;
            };
            let turn = a.turn;
            if a.word.is_none()
                || !self.inventory.live.contains_key(&addr)
                || self.shared_activity.looked.get(&addr) == Some(&turn)
            {
                continue;
            }
            self.shared_activity.looked.insert(addr.clone(), turn);
            if a.seen_turn.is_some_and(|s| s >= turn) {
                continue;
            }
            // Shown as seen now, not after the core's round trip.
            changed |= self.model.set_turn(&addr, turn, Some(turn));
            self.shared_activity.written_seen.insert(addr.clone(), turn);
            let core = self.core.clone();
            cx.spawn(async move |this, cx| {
                let params =
                    json!({ "terminal": addr, "labels": { "herdr.seen": turn.to_string() } });
                let Err(e) = cx
                    .background_executor()
                    .spawn(async move { core.call("terminal.label", params) })
                    .await
                else {
                    return;
                };
                tracing::warn!("seen label for {addr}: {e:#}");
                let _ = this.update(cx, |this, _| {
                    if this.shared_activity.written_seen.get(&addr) == Some(&turn) {
                        this.shared_activity.written_seen.remove(&addr);
                        this.shared_activity.looked.remove(&addr);
                    }
                });
            })
            .detach();
        }
        changed
    }

    /// The terminal view a pane shows: the swapped-in one, else its own.
    pub(in crate::window) fn pane_term(&self, pane: &str) -> Option<&MountedTerminal> {
        self.swapped
            .get(pane)
            .and_then(|_| self.terms.get(&format!("{pane}{SWAP}")))
            .or_else(|| self.terms.get(pane))
    }

    /// Tells the core where each terminal lives, in words: the `where` label,
    /// `<space> / <tab>`, which hc shows in its picker and `ls`.
    /// Sub-agents get their parent's. The ids (`herdr.space`,
    /// `herdr.tab`) are what the app groups by; only this follows renames
    /// and moves. Written only when it changes.
    pub(in crate::window) fn write_where(&mut self, cx: &mut Context<Self>) {
        let m = &self.model;
        let home = home();
        let mut want: HashMap<String, String> = HashMap::new();
        for p in &m.spaces {
            let name = m.space_name(p, &home);
            for c in &p.tabs {
                for a in model::addresses(&c.root) {
                    want.insert(a, format!("{name} / {}", Model::tab_name(p, c)));
                }
            }
        }
        for addr in self.inventory.live.keys() {
            if want.contains_key(addr) {
                continue;
            }
            let mut cur = addr.clone();
            for _ in 0..32 {
                let Some(p) = self
                    .inventory
                    .live
                    .get(&cur)
                    .and_then(|r| r.get("parent"))
                    .and_then(Value::as_str)
                else {
                    break;
                };
                if let Some(place) = want.get(p).cloned() {
                    want.insert(addr.clone(), place);
                    break;
                }
                cur = p.to_owned();
            }
        }
        self.shared_activity
            .written_where
            .retain(|a, _| self.inventory.live.contains_key(a));
        for (addr, place) in want {
            if self.shared_activity.written_where.get(&addr) == Some(&place)
                || !self.inventory.live.contains_key(&addr)
            {
                continue;
            }
            // Off the UI thread (a terminal on a slow machine answers late); a
            // failed write is forgotten so the next publish tries again.
            self.shared_activity
                .written_where
                .insert(addr.clone(), place.clone());
            let core = self.core.clone();
            cx.spawn(async move |this, cx| {
                let params = json!({ "terminal": addr, "labels": { "where": place } });
                let Err(e) = cx
                    .background_executor()
                    .spawn(async move { core.call("terminal.label", params) })
                    .await
                else {
                    return;
                };
                tracing::warn!("where label for {addr}: {e:#}");
                let _ = this.update(cx, |this, _| {
                    if this.shared_activity.written_where.get(&addr) == Some(&place) {
                        this.shared_activity.written_where.remove(&addr);
                    }
                });
            })
            .detach();
        }
    }

    /// The machine a space's terminals run on, None for this one.
    pub(in crate::window) fn require_document(&self, machine: Option<&str>) -> Result<(), String> {
        match self.documents.get(machine.unwrap_or("")) {
            Some(slot) if slot.available => Ok(()),
            Some(slot) => Err(slot.error.clone().unwrap_or_else(|| {
                "This machine's layout is unavailable. Try again when it reconnects.".into()
            })),
            None => Err(match machine {
                Some(m) => format!(
                    "Herdr has no machine called {m}. See hc machine ls; machines added with --temp stay out of Herdr."
                ),
                None => {
                    "This machine's layout is unavailable. Try again when it reconnects.".into()
                }
            }),
        }
    }

    pub(in crate::window) fn machine_of(&self, space: &str) -> Option<String> {
        self.model.space(space).and_then(|p| p.machine.clone())
    }

    pub(in crate::window) fn space_for_tab(&self, space: Option<String>) -> Result<String, String> {
        let space = space
            .or_else(|| self.model.active_space().map(|p| p.id.clone()))
            .ok_or("no space yet: make one first (space.new)")?;
        if self.model.space(&space).is_none() {
            return Err(format!("no space {space:?}"));
        }
        Ok(space)
    }
}
