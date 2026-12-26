mod agents;
mod desktop;
mod layouts;
mod panes;
mod spaces;
mod tabs;
mod terminals;

use crate::mods;
use crate::window::AppWindow;
use gpui::*;
use serde_json::{Value, json};

enum Update {
    Handled,
    Sync,
    SyncWithReply(Value),
}

impl AppWindow {
    pub(in crate::window) fn dispatch(
        &mut self,
        name: &str,
        args: &Value,
        person: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        // A popup can still own the keyboard when the previous one closes.
        // Never send its input to the fallback terminal pane.
        if person
            && matches!(
                name,
                "terminal.paste" | "terminal.paste_image" | "terminal.send_key"
            )
            && mods::whistle_owner().is_some()
            && self.whistle_input_yielded(window, cx)
            && !self
                .terms
                .values()
                .any(|t| t.view.read(cx).focus_handle().is_focused(window))
        {
            return Ok(json!({"ok":true}));
        }
        let before = self.action_target(name, args);
        let update = match name.split('.').next() {
            Some("space") => self.space_command(name, args, person, window, cx),
            Some("tab") => self.tab_command(name, args, person, window, cx),
            Some("pane") => self.pane_command(name, args, person, window, cx),
            Some("terminal") => self.terminal_command(name, args, person, window, cx),
            Some("agent") => self.agent_command(name, args, window, cx),
            Some("layout") => self.layout_command(name, args, window, cx),
            _ => self.desktop_command(name, args, person, window, cx),
        }?;
        let reply = match update {
            Update::Handled => return Ok(json!({"ok":true})),
            Update::Sync => json!({"ok":true}),
            Update::SyncWithReply(value) => value,
        };
        if let Some((old, target)) = before {
            self.history.record(
                name,
                old,
                &self.model,
                target.as_deref(),
                &self.inventory.live,
            );
        } else if matches!(name, "tab.new" | "space.new")
            && let Some(space) = reply["space"].as_str()
        {
            self.history
                .push(format!("New session · {space} · processes started"), None);
        }
        self.sync_views(window, cx);
        Ok(reply)
    }
}
