use super::Update;
use crate::model;
use crate::window::AppWindow;
use gpui::*;
use serde_json::{Value, json};

impl AppWindow {
    pub(super) fn tab_command(
        &mut self,
        name: &str,
        args: &Value,
        person: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Update, String> {
        let active_tab = self.model.active_tab().map(|c| c.id.clone());
        match name {
            "tab.new" => {
                let Some(focus) = Self::focus_requested(args) else {
                    return Err("tab.new focus is true or false".into());
                };
                let name = Self::text_arg(args, "name").unwrap_or_default();
                let Some(m) = Self::string_arg(args, "mod") else {
                    return Ok(Update::Handled);
                };
                let r = self.new_mod_tab(
                    Self::string_arg(args, "space"),
                    name,
                    m,
                    args.get("props").cloned().unwrap_or(Value::Null),
                    focus,
                );
                return r.map(Update::SyncWithReply);
            }
            "tab.close" => {
                let Some(id) = Self::string_arg(args, "id").or(active_tab) else {
                    return Err("no tab to close".into());
                };
                let Some(p) = self.model.space_of(&id).filter(|p| p.tab(&id).is_some()) else {
                    return Err(format!("no tab {id:?}"));
                };
                // The last tab takes its space with it: ask like closing the space.
                if p.tabs.len() == 1 {
                    let mut close = json!({ "id": p.id });
                    close["confirmed"] = args.get("confirmed").cloned().unwrap_or(Value::Null);
                    return self
                        .dispatch("space.close", &close, person, window, cx)
                        .map(|_| Update::Handled);
                }
                if person
                    && self.layout_name == "main"
                    && self.ask_close(name, &id, args, window, cx)?
                {
                    return Ok(Update::Handled);
                }
                let closed = self.closed_layout(person, args, name, &id);
                let (addrs, _) = self.model.remove_tab(&id);
                self.close_terminals(addrs, closed, cx);
            }
            "tab.rename" => {
                let Some(id) = Self::string_arg(args, "id").or(active_tab) else {
                    return Err("no tab to rename".into());
                };
                let Some(name) = Self::text_arg(args, "name") else {
                    return Err("tab.rename needs name (empty: its number)".into());
                };
                let Some(c) = self.model.tab_mut(&id) else {
                    return Err(format!("no tab {id:?}"));
                };
                c.name = name.trim().to_owned();
            }
            "tab.move" => {
                let Some(id) = Self::string_arg(args, "id").or(active_tab) else {
                    return Err("no tab".into());
                };
                let moved = match (
                    args.get("index").and_then(Value::as_u64),
                    args.get("by").and_then(Value::as_i64),
                ) {
                    (Some(i), None) => self.model.move_tab(&id, i as usize),
                    (None, Some(by)) => self.model.shift_tab(&id, by),
                    _ => return Err("tab.move needs index or by".into()),
                };
                if !moved {
                    return Err(format!("no tab {id:?}"));
                }
            }
            "tab.settle" | "tab.unsettle" => {
                let Some(id) = Self::string_arg(args, "id").or(active_tab) else {
                    return Err("no tab".into());
                };
                let found = if name == "tab.settle" {
                    self.model.settle(&id, model::now_ms())
                } else {
                    self.model.tab(&id).is_some() && {
                        self.model.unsettle(&id);
                        true
                    }
                };
                if !found {
                    return Err(format!("no tab {id:?}"));
                }
            }
            "tab.select" => {
                // By position among the tabs the lists show (settled ones are put away).
                let id = Self::string_arg(args, "id").or_else(|| {
                    let i = args.get("index").and_then(Value::as_u64)? as usize;
                    self.model
                        .active_space()?
                        .tabs
                        .iter()
                        .filter(|c| c.settled.is_none())
                        .nth(i.checked_sub(1)?)
                        .map(|c| c.id.clone())
                });
                if !id.is_some_and(|id| self.model.select_tab(&id)) {
                    return Err("no such tab".into());
                }
            }
            "tab.next" | "tab.prev" => {
                if let Some(p) = self.model.active_space()
                    && let Some(i) = active_tab
                        .as_ref()
                        .and_then(|c| p.tabs.iter().position(|x| x.id == *c))
                {
                    let n = p.tabs.len();
                    let step = |k: usize| {
                        if name == "tab.next" {
                            (i + k) % n
                        } else {
                            (i + n * k - k) % n
                        }
                    };
                    if let Some(id) = (1..n)
                        .map(|k| &p.tabs[step(k)])
                        .find(|c| c.settled.is_none())
                        .map(|c| c.id.clone())
                    {
                        self.model.select_tab(&id);
                    }
                }
            }
            _ => return Err(format!("unhandled command {name:?}")),
        }
        Ok(Update::Sync)
    }
}
