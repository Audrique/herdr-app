use crate::model::Model;
use crate::mods;
use crate::window::views::overlays::{mod_overlay, terminal_menu_spec};
use crate::window::{AppWindow, home};
use gpui::*;
use serde_json::{Value, json};

impl AppWindow {
    /// Prompts for a name, then runs the rename command with it.
    /// The prompt starts with the name someone gave, empty for an automatic one.
    pub(in crate::window) fn ask_name(
        &mut self,
        name: &str,
        mut args: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !args.is_object() {
            args = json!({});
        }
        let (title, hint, current) = match name {
            "space.rename" => {
                let id = Self::string_arg(&args, "id").or_else(|| self.model.active.clone());
                let current = id
                    .as_deref()
                    .and_then(|i| self.model.space(i))
                    .map(|p| p.name.clone());
                args["id"] = json!(id);
                let title = if self.layout_name == "main" {
                    "rename session"
                } else {
                    "rename space"
                };
                (title, "empty: named after its folder", current)
            }
            "pane.rename" => {
                let id = Self::string_arg(&args, "pane").or_else(|| self.model.focused_pane());
                let current = id
                    .as_deref()
                    .and_then(|i| self.model.tab_of(i)?.root.find(i)?.title.clone());
                args["pane"] = json!(id);
                ("rename pane", "empty: unnamed", current)
            }
            "agent.rename" => {
                let current = Self::text_arg(&args, "terminal")
                    .and_then(|addr| self.inventory.live.get(addr))
                    .and_then(|r| r["labels"][Self::AGENT_NAME_LABEL].as_str())
                    .map(str::to_owned);
                ("rename agent", "empty: automatic name", current)
            }
            _ => {
                let id = Self::string_arg(&args, "id")
                    .or_else(|| self.model.active_tab().map(|c| c.id.clone()));
                let current = id
                    .as_deref()
                    .and_then(|i| self.model.tab(i))
                    .map(|c| c.name.clone());
                args["id"] = json!(id);
                ("rename tab", "empty: its number", current)
            }
        };
        // Once: a second rename press closes the open prompt instead of stacking another.
        if self.overlays.iter().any(|o| o.id == "rename") {
            self.close_overlay("rename", window, cx);
            return;
        }
        let spec = json!({ "mod": "prompt", "kind": "dialog", "width": 380,
        "props": { "title": title, "value": current.as_deref().unwrap_or(""), "hint": hint, "command": { "name": name, "args": args } } });
        self.open_overlay("rename".into(), spec, window, cx);
    }

    // Called after last-pane / last-tab escalation. Confirm the actual scope once,
    // not the old focus, and never apply a response to newly added work.
    pub(in crate::window) fn ask_close(
        &mut self,
        command: &str,
        id: &str,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<bool, String> {
        if args["confirmed"] == true {
            return Ok(false);
        } // Already reviewed, e.g. by the worktree mod.
        let (title, space, tab) = match command {
            "space.close" => ("Close session?", self.model.space(id), None),
            "tab.close" => ("Close tab?", self.model.space_of(id), self.model.tab(id)),
            "pane.close" => (
                "Close pane?",
                self.model.space_of(id),
                self.model.tab_of(id),
            ),
            _ => unreachable!(),
        };
        let space = space.expect("validated close target");
        let mut detail = self.model.space_name(space, &home());
        if let Some(tab) = tab {
            detail.push_str(&format!(" · tab {}", Model::tab_name(space, tab)));
        } else {
            detail.push_str(&format!(" · tabs: {}", space.tabs.len()));
        }
        let mut affected = Vec::new();
        let mut terminals = 0;
        for t in space
            .tabs
            .iter()
            .filter(|t| tab.is_none_or(|selected| selected.id == t.id))
        {
            for pane in t
                .root
                .panes()
                .into_iter()
                .filter(|p| command != "pane.close" || p.id == id)
            {
                if command == "pane.close" {
                    detail.push_str(&format!(
                        " · {}",
                        pane.title
                            .as_deref()
                            .or_else(|| pane.terminal())
                            .unwrap_or("mod pane")
                    ));
                }
                if pane.terminal().is_some() {
                    terminals += 1;
                }
                affected.push((&t.id, &pane.id, pane.terminal()));
            }
        }
        detail.push_str(&format!(
            "\nPanes: {} · Terminals to end: {terminals}",
            affected.len()
        ));
        let scope = json!([command, id, space.id, detail, affected]);
        if args["confirmed"] == scope {
            return Ok(false);
        }
        if args["confirmed"].is_array() {
            return Err("Close target changed. Review it again.".into());
        }
        let key = if command == "pane.close" {
            "pane"
        } else {
            "id"
        };
        self.confirm(
            title,
            &detail,
            command,
            json!({key: id, "confirmed": scope}),
            window,
            cx,
        );
        Ok(true)
    }

    pub(in crate::window) fn confirm(
        &mut self,
        title: &str,
        detail: &str,
        command: &str,
        args: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let spec = json!({ "mod": "confirm", "kind": "dialog", "width": 380,
        "props": { "title": title, "detail": detail, "command": { "name": command, "args": args } } });
        self.open_overlay(mods::new_overlay_id(), spec, window, cx);
    }

    pub(in crate::window) fn open_menu(
        &mut self,
        tab: &str,
        target: Value,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(p) = at {
            self.pointer = p;
        }
        let requested = self.chrome.terminal_menu.as_deref().unwrap_or("menu");
        let name = if self.view_mod(requested).is_some() {
            requested
        } else {
            tracing::warn!(
                mod_name = requested,
                "terminal menu mod not found; using menu"
            );
            "menu"
        };
        let defaults = self
            .view_mod(name)
            .map(|f| mod_overlay(&f.dir))
            .unwrap_or_else(|| json!({}));
        let spec = terminal_menu_spec(name, &defaults, tab, target);
        self.open_overlay(mods::new_overlay_id(), spec, window, cx);
    }
}
