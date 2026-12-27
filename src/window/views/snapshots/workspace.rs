//! Derive mod rows, tab activity and Core location labels from the same panes.
use crate::layout::{Content, Node};
use crate::model::{Space, Tab, TabActivity};
use crate::window::input::{overlay_terminal_block, terminal_block};
use crate::window::session::terminals::program;
use crate::window::{AppWindow, home};
use gpui::App;
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Workspace {
    pub spaces: Vec<Value>,
    pub panes: Vec<Value>,
    pub agents: Vec<Value>,
    pub focused: Value,
    pub places: HashMap<String, String>,
}

struct TabRow<'a> {
    space: &'a Space,
    space_name: &'a str,
    tab: &'a Tab,
    index: usize,
    name: &'a str,
    focused: Option<&'a str>,
}

impl AppWindow {
    pub(super) fn workspace_snapshot(&self, cx: &App) -> Workspace {
        let home = home();
        let m = &self.model;
        let active = m.active_index();
        let block = overlay_terminal_block(&self.overlays, self.window_terminal.as_deref())
            .or_else(|| terminal_block(self.shown_chrome(), self.focused_pane.as_deref()));
        let mut snapshot = Workspace {
            focused: self.focused_snapshot(block).unwrap_or_default(),
            ..Default::default()
        };
        for (index, space) in m.spaces.iter().enumerate() {
            let space_name = m.space_name(space, &home);
            let selected = space.active_tab();
            let first = selected.and_then(Tab::focused_node);
            let branch = first
                .and_then(Node::terminal)
                .and_then(|a| m.folder_info.get(a))
                .and_then(|f| f.branch.as_ref());
            let mut tabs = Vec::with_capacity(space.tabs.len());
            let mut status = None;
            for (i, tab) in space.tabs.iter().enumerate() {
                let name = tab.display_name(i);
                let current = selected.is_some_and(|t| t.id == tab.id);
                let shown = current && active == Some(index);
                let focused = first
                    .filter(|_| shown && block.is_none())
                    .map(|n| n.id.as_str());
                let row = TabRow {
                    space,
                    space_name: &space_name,
                    tab,
                    index: i + 1,
                    name: &name,
                    focused,
                };
                let panes = self.tab_panes(tab, shown);
                let count = panes.len();
                let activity = snapshot.add_panes(self, cx, row, panes);
                status = status.max(activity.status);
                tabs.push(json!({
                    "id": tab.id, "index": i + 1, "name": name, "named": !tab.name.is_empty(),
                    "active": current, "status": activity.status, "panes": count, "zoomed": tab.is_zoomed(),
                    "settled": tab.settled.is_some(), "settled_at": tab.settled,
                    "changed_at": activity.changed_at, "working_since": activity.working_since,
                }));
            }
            snapshot.spaces.push(json!({
                "id": space.id, "index": index + 1, "name": space_name, "named": !space.name.is_empty(),
                "folder": space.folder, "project": space.rest.get("nix_project"), "machine": space.machine,
                "branch": branch, "active": active == Some(index), "status": status, "tabs": tabs,
            }));
        }
        snapshot
    }

    fn focused_snapshot(&self, block: Option<&Node>) -> Option<Value> {
        let space = self.model.active_space()?;
        let tab = space.active_tab()?;
        let agent = self.shown_agent();
        let (pane, terminal, shown) = match block {
            Some(block) => (None, block.terminal(), None),
            None => {
                let pane = tab.focused_node()?;
                (Some(&pane.id), pane.terminal(), self.swapped.get(&pane.id))
            }
        };
        let cwd = if pane.is_some() && self.shows_agent() {
            agent.as_deref()
        } else {
            terminal
        }
        .and_then(|a| self.directories.cwds.get(a));
        Some(json!({
            "space": space.id, "tab": tab.id, "terminal": terminal,
            "shown": shown, "pane": pane, "agent": agent, "cwd": cwd,
        }))
    }
}

impl Workspace {
    fn add_panes(
        &mut self,
        window: &AppWindow,
        cx: &App,
        row: TabRow<'_>,
        panes: Vec<(&Node, bool)>,
    ) -> TabActivity {
        let mut activity = TabActivity::default();
        let zoomed_pane = row.tab.zoomed_pane();
        for (pane, movable) in panes {
            let focused = row.focused == Some(pane.id.as_str());
            let zoomed = zoomed_pane == Some(pane.id.as_str());
            if let Some(Content::Mod { name, .. }) = pane.content() {
                self.panes.push(json!({
                    "pane": pane.id, "terminal": null, "mod": name, "tab": row.tab.id, "title": name,
                    "name": pane.title, "focused": focused, "zoomed": zoomed, "movable": movable,
                }));
                continue;
            }
            let Some(addr) = pane.terminal() else {
                continue;
            };
            self.places.insert(
                addr.to_owned(),
                format!("{} / {}", row.space_name, row.name),
            );
            let record = window.inventory.live.get(addr);
            let agent = window.model.agent(addr);
            let status = agent.and_then(|a| activity.record(a));
            let app = agent.and_then(|a| a.app.as_deref());
            let program = program(record);
            let title = window
                .terms
                .get(&pane.id)
                .map(|t| t.view.read(cx).title.as_str())
                .or_else(|| record?.get("title")?.as_str())
                .unwrap_or_default();
            self.panes.push(json!({
                "pane": pane.id, "terminal": addr, "tab": row.tab.id, "title": title, "name": pane.title,
                "cwd": window.directories.cwds.get(addr),
                "branch": window.model.folder_info.get(addr).and_then(|f| f.branch.as_ref()),
                "status": status, "app": app, "program": program,
                "focused": focused, "zoomed": zoomed, "movable": movable,
            }));
            if let (Some(agent), Some(status)) = (agent, status) {
                let pinned = record
                    .and_then(|r| r.pointer("/labels/herdr.pinned"))
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty());
                self.agents.push(json!({
                    "address": addr, "pane": pane.id, "space": row.space.id, "space_name": row.space_name,
                    "tab": row.tab.id, "tab_index": row.index, "tab_name": row.name, "pane_name": pane.title,
                    "status": status, "app": app, "program": program, "title": title, "seq": agent.seq,
                    "since": record.and_then(crate::core::events::agent_since), "pinned": pinned, "focused": focused,
                }));
            }
        }
        activity
    }
}
