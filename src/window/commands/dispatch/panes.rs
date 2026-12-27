use super::Update;
use crate::window::input::navigation::swap_by;
use crate::window::{AppWindow, SwapBy};
use gpui::*;
use serde_json::{Value, json};

impl AppWindow {
    pub(super) fn pane_command(
        &mut self,
        name: &str,
        args: &Value,
        person: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Update, String> {
        match name {
            "pane.rename" => {
                let Some(pane) =
                    Self::string_arg(args, "pane").or_else(|| self.model.focused_pane())
                else {
                    return Err("no pane to rename".into());
                };
                let Some(name) = Self::text_arg(args, "name") else {
                    return Err("pane.rename needs name (empty: unnamed)".into());
                };
                let tab = self.model.tab_of(&pane).map(|c| c.id.clone());
                let Some(node) = tab
                    .and_then(|t| self.model.tab_mut(&t))
                    .and_then(|c| c.root.find_mut(&pane))
                    .filter(|n| n.is_pane())
                else {
                    return Err(format!("no pane {pane:?}"));
                };
                let name = name.trim();
                node.title = (!name.is_empty()).then(|| name.to_owned());
            }
            "pane.split" => {
                let axis = Self::split_axis(args)?;
                let Some(name) = Self::string_arg(args, "mod") else {
                    return Ok(Update::Handled);
                };
                let r = self.split_mod(
                    Self::string_arg(args, "pane"),
                    axis,
                    name,
                    args.get("props").cloned().unwrap_or(Value::Null),
                );
                return r.map(Update::SyncWithReply);
            }
            "pane.close" => {
                let Some(pane) =
                    Self::string_arg(args, "pane").or_else(|| self.model.focused_pane())
                else {
                    return Err("no pane to close".into());
                };
                let Some(c) = self.model.tab_of(&pane) else {
                    return Err(format!("no pane {pane:?}"));
                };
                if !c
                    .root
                    .find(&pane)
                    .is_some_and(|n| n.is_pane() && n.closable())
                {
                    return Ok(Update::Handled);
                }
                if c.root.panes().len() == 1 {
                    let id = c.id.clone();
                    return self
                        .dispatch("tab.close", &json!({ "id": id }), person, window, cx)
                        .map(|_| Update::Handled);
                }
                if person
                    && self.layout_name == "main"
                    && self.ask_close(name, &pane, args, window, cx)?
                {
                    return Ok(Update::Handled);
                }
                let closed = self.closed_layout(person, args, name, &pane);
                let addr = self.model.address_of(&pane);
                self.model.remove_pane(&pane);
                self.close_terminals(addr.into_iter().collect(), closed, cx);
            }
            "pane.zoom" => {
                if let Some(pane) =
                    Self::string_arg(args, "pane").or_else(|| self.model.focused_pane())
                {
                    self.model.toggle_zoom(&pane);
                }
            }
            "pane.focus" => {
                if Self::text_arg(args, "pane").is_none()
                    && let Some(terminal) = Self::text_arg(args, "terminal")
                    && let Some(block) = self
                        .shown_chrome()
                        .visible_blocks()
                        .into_iter()
                        .find(|n| n.terminal() == Some(terminal))
                {
                    let id = block.id.clone();
                    self.focused_block = None;
                    self.focused_pane = Some(id.clone());
                    self.synced_model_pane = self.model.focused_pane();
                    if !self.overlays.iter().any(|o| o.kind.modal_keys())
                        && let Some(f) = self.pane_focus(&id, cx)
                    {
                        f.focus(window, cx);
                    }
                    self.publish_snapshot(cx);
                    cx.notify();
                    return Ok(Update::Handled);
                }
                let pane = Self::string_arg(args, "pane").or_else(|| {
                    Self::text_arg(args, "terminal").and_then(|t| self.model.pane_of(t))
                });
                let Some(p) = pane.filter(|p| self.model.tab_of(p).is_some()) else {
                    return Err("no such pane".into());
                };
                self.focused_block = None;
                self.model.focus_pane(&p);
                self.focused_pane = None;
                self.agent = self.model.address_of(&p);
                self.swapped.remove(&p);
            }
            "pane.go" => {
                let dir = Self::text_arg(args, "direction").unwrap_or_default();
                if !matches!(dir, "left" | "right" | "up" | "down") {
                    return Err(format!(
                        "{name} direction is left, right, up or down, not {dir:?}"
                    ));
                }
                self.move_focus(dir, window, cx);
                return Ok(Update::Handled);
            }
            "pane.resize" => {
                let dir = Self::string_arg(args, "direction").unwrap_or_default();
                let amount = args.get("px").and_then(Value::as_f64).unwrap_or(40.0) as f32;
                let Some(pane) =
                    Self::string_arg(args, "pane").or_else(|| self.model.focused_pane())
                else {
                    return Err("no pane to resize".into());
                };
                self.resize_pane(&pane, &dir, amount)?;
                self.save_layout_changes();
            }
            "pane.swap" => {
                let by = swap_by(args)?;
                let explicit = Self::text_arg(args, "pane").is_some();
                let pane = Self::string_arg(args, "pane").or_else(|| self.model.focused_pane());
                match (by, pane) {
                    (SwapBy::Direction(dir), Some(pane)) => self.swap_pane(&pane, explicit, dir),
                    (SwapBy::Direction(_), None) => Ok(()),
                    (SwapBy::Target(target), Some(pane)) => self.model.swap_panes(&pane, target),
                    (SwapBy::Target(_), None) => Err("no pane to swap".into()),
                }?;
            }
            _ => return Err(format!("unhandled command {name:?}")),
        }
        Ok(Update::Sync)
    }
}
