use super::Update;
use crate::window::AppWindow;
use gpui::*;
use serde_json::Value;

impl AppWindow {
    pub(super) fn agent_command(
        &mut self,
        name: &str,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Update, String> {
        match name {
            "agent.rename" => {
                let terminal = Self::text_arg(args, "terminal").unwrap_or_default();
                let Some(name) = Self::text_arg(args, "name") else {
                    return Err("agent.rename needs name (empty: automatic)".into());
                };
                if !self.inventory.live.contains_key(terminal) {
                    return Err(format!("no running terminal {terminal:?}"));
                }
                self.change_agent_label(
                    terminal,
                    Self::AGENT_NAME_LABEL,
                    name.trim(),
                    None,
                    window,
                    cx,
                );
            }
            "agent.focus" => {
                let t = Self::text_arg(args, "terminal")
                    .unwrap_or_default()
                    .to_owned();
                if !self.inventory.live.contains_key(&t) {
                    return Err(format!("no running terminal {t:?}"));
                }
                self.focus_agent(&t);
            }
            "agent.next" | "agent.prev" => {
                let order = self.agent_order();
                if order.is_empty() {
                    return Ok(Update::Handled);
                }
                let current = self.shown_agent().map(|address| self.root_agent(&address));
                let n = order.len();
                let next =
                    match current.and_then(|c| order.iter().position(|address| *address == c)) {
                        Some(i) if name == "agent.next" => (i + 1) % n,
                        Some(i) => (i + n - 1) % n,
                        None if name == "agent.next" => 0,
                        None => n - 1,
                    };
                let addr = order[next].clone();
                self.focus_agent(&addr);
            }
            "agent.select" => {
                let Some(index) = args
                    .get("index")
                    .and_then(Value::as_u64)
                    .and_then(|i| i.checked_sub(1))
                else {
                    return Err("agent.select needs an index (1 = first)".into());
                };
                let Some(addr) = usize::try_from(index)
                    .ok()
                    .and_then(|i| self.agent_order().into_iter().nth(i))
                else {
                    return Err("no such agent".into());
                };
                self.focus_agent(&addr);
            }
            _ => return Err(format!("unhandled command {name:?}")),
        }
        Ok(Update::Sync)
    }
}
