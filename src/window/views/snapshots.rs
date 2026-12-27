use crate::layout::Content;
use crate::model::Model;
use crate::window::input::{overlay_terminal_block, terminal_block};
use crate::window::session::terminals::{program_of, running_argv};
use crate::window::views::slots;
use crate::window::{AppWindow, home};
use crate::{model, mods};
use gpui::*;
use serde_json::{Value, json};

impl AppWindow {
    pub(in crate::window) fn publish_selection(
        &self,
        address: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let selection = self
            .shown_terminal_view(address, window, cx)
            .ok()
            .and_then(|view| view.read(cx).selection());
        let changed = mods::publish_selection(address, json!(selection));
        self.publish_focused_selection(window, cx);
        if changed {
            self.refresh_snapshot_mods(cx);
        }
    }

    pub(in crate::window) fn publish_focused_selection(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let selection = self
            .focused_terminal(window, cx)
            .and_then(|t| t.view.read(cx).selection());
        if mods::publish_focused_selection(json!(selection)) {
            self.refresh_snapshot_mods(cx);
        }
    }

    /// How a terminal shows (`program` for mods): its agent, else what it runs.
    fn program(&self, addr: &str) -> Value {
        let rec = self.inventory.live.get(addr).and_then(Value::as_object);
        program_of(
            rec.and_then(|r| r.get("report")).unwrap_or(&Value::Null),
            rec.and_then(running_argv),
        )
    }

    pub(in crate::window) fn publish_layout_options(&self) -> bool {
        let values = self
            .chrome
            .resolve_options(&self.person.layouts[&self.layout_name]);
        mods::publish_layout_options(values)
    }

    /// Tells mods what changed (they re-render only if something did).
    pub(in crate::window) fn publish_snapshot(&mut self, cx: &mut Context<Self>) {
        if mods::publish_layout(&self.chrome) {
            self.refresh_snapshot_mods(cx);
        }
        self.publish_model(cx);
    }

    pub(in crate::window) fn publish_model(&mut self, cx: &mut Context<Self>) {
        self.track_launch_view();
        self.sync_terminal_padding(cx);
        let m = &self.model;
        let home = home();
        let spaces: Vec<Value> = m
            .spaces
            .iter()
            .enumerate()
            .map(|(i, p)| {
                // The branch of the terminal the space shows first.
                let first = p
                    .active_tab()
                    .and_then(|c| c.focused_pane())
                    .and_then(|pane| m.address_of(&pane));
                let branch = first
                    .and_then(|a| m.folder_info.get(&a))
                    .and_then(|f| f.branch.clone());
                model::space_json(m, p, i, branch.as_deref(), &home)
            })
            .collect();
        // A window's terminal with the keyboard first, then a layout terminal block.
        let block = overlay_terminal_block(&self.overlays, self.window_terminal.as_deref())
            .or_else(|| terminal_block(self.shown_chrome(), self.focused_pane.as_deref()));
        let focused_pane = if block.is_some() {
            None
        } else {
            m.focused_pane()
        };
        let mut agents = Vec::new();
        let mut panes = Vec::new();
        for pr in &m.spaces {
            for (ci, ctx) in pr.tabs.iter().enumerate() {
                for p in ctx.root.panes() {
                    let focused = m.active.as_deref() == Some(pr.id.as_str())
                        && focused_pane.as_deref() == Some(p.id.as_str());
                    let zoomed = ctx.zoomed.as_deref() == Some(p.id.as_str());
                    // A mod pane: what it shows, no terminal.
                    if let Some(Content::Mod { name, .. }) = p.content() {
                        panes.push(json!({ "pane": p.id, "terminal": null, "mod": name, "tab": ctx.id, "title": name, "name": p.title, "focused": focused, "zoomed": zoomed, "movable": self.pane_movable(&p.id) }));
                        continue;
                    }
                    let Some(addr) = p.terminal() else { continue };
                    let a = m.agents.get(addr);
                    let title = self
                        .terms
                        .get(&p.id)
                        .map(|t| t.view.read(cx).title.clone())
                        .or_else(|| {
                            self.inventory
                                .live
                                .get(addr)
                                .and_then(|r| r.get("title"))
                                .and_then(Value::as_str)
                                .map(str::to_owned)
                        });
                    panes.push(json!({
                    "pane": p.id, "terminal": addr, "tab": ctx.id, "title": title.clone().unwrap_or_default(), "name": p.title,
                    "cwd": self.directories.cwds.get(addr), "branch": m.folder_info.get(addr).and_then(|f| f.branch.clone()),
                    "status": m.status(addr), "app": a.and_then(|a| a.app.clone()), "program": self.program(addr),
                    "focused": focused, "zoomed": zoomed, "movable": self.pane_movable(&p.id),
                }));
                    let Some(status) = m.status(addr) else {
                        continue;
                    };
                    agents.push(json!({
                    "address": addr, "pane": p.id, "space": pr.id, "space_name": m.space_name(pr, &home),
                    "tab": ctx.id, "tab_index": ci + 1, "tab_name": Model::tab_name(pr, ctx), "pane_name": p.title,
                    "status": status, "app": a.and_then(|a| a.app.clone()), "program": self.program(addr), "title": title.unwrap_or_default(),
                    "seq": a.map(|a| a.seq).unwrap_or(0),
                    "since": self.inventory.live.get(addr).and_then(crate::core::events::agent_since),
                    "pinned": self.inventory.live.get(addr).and_then(|r| r.pointer("/labels/herdr.pinned")).and_then(Value::as_str).is_some_and(|v| !v.is_empty()),
                    "focused": m.active.as_deref() == Some(pr.id.as_str()) && focused_pane.as_deref() == Some(p.id.as_str()),
                }));
                }
            }
        }
        let focused = m.active_space().and_then(|p| {
        let ctx = p.active_tab()?;
        if let Some(block) = block {
            let address = block.terminal()?;
            return Some(json!({ "space": p.id, "tab": ctx.id, "pane": null, "terminal": address,
                "shown": null, "agent": self.shown_agent(), "cwd": self.directories.cwds.get(address) }));
        }
        let pane = ctx.focused_pane()?;
        let cwd = (if self.shows_agent() { self.shown_agent() } else { m.address_of(&pane) }).and_then(|a| self.directories.cwds.get(&a).cloned());
        Some(json!({ "space": p.id, "tab": ctx.id, "terminal": m.address_of(&pane), "shown": self.swapped.get(&pane),
            "pane": pane, "agent": self.shown_agent(), "cwd": cwd }))
    });
        let machines = self
            .documents
            .iter()
            .map(|(name, slot)| {
                json!({
                    "name": (!name.is_empty()).then_some(name), "layout": slot.layout(),
                })
            })
            .collect();
        let mut changed = mods::publish_machines(Value::Array(machines));
        changed |= mods::publish_spaces(Value::Array(spaces));
        changed |= mods::publish_agents(Value::Array(agents));
        changed |= mods::publish_panes(Value::Array(panes));
        changed |= mods::publish_focused(focused.unwrap_or(Value::Null));
        changed |= mods::publish_floats(self.float_placements());
        if changed {
            self.refresh_snapshot_mods(cx);
        }
        self.write_where(cx);
    }

    /// Which copies are on screen, for `<mod>.<command>` (`mods::send_command`).
    pub(in crate::window) fn publish_shown_copies(&self) {
        let shown = self.mod_slots(slots::Copies::Shown);
        let owner = if self.layout_name == "main" && cfg!(target_os = "linux") {
            shown
                .get("whistle-anchor")
                .filter(|inst| inst.name == "nix-whistle")
                .and_then(|inst| {
                    self.copies
                        .get("whistle-anchor")
                        .filter(|c| c.inst == *inst && c.root.is_some())
                })
                .map(|c| c.id)
        } else {
            None
        };
        self.whistle.keyboard.select(owner);
        mods::set_shown_copies(
            shown
                .iter()
                .filter_map(|(s, i)| self.copies.get(s).filter(|c| c.inst == *i))
                .map(|c| c.id)
                .collect(),
        );
    }
}
