mod workspace;

use crate::mods;
use crate::window::AppWindow;
use crate::window::views::slots;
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
        let workspace = self.workspace_snapshot(cx);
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
        changed |= mods::publish_spaces(Value::Array(workspace.spaces));
        changed |= mods::publish_agents(Value::Array(workspace.agents));
        changed |= mods::publish_panes(Value::Array(workspace.panes));
        changed |= mods::publish_focused(workspace.focused);
        changed |= mods::publish_floats(self.float_placements());
        if changed {
            self.refresh_snapshot_mods(cx);
        }
        self.write_where(workspace.places, cx);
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
