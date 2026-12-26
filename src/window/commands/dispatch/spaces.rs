use super::Update;
use crate::mods;
use crate::window::session::history;
use crate::window::{AppWindow, home};
use gpui::*;
use serde_json::{Value, json};

impl AppWindow {
    pub(super) fn space_command(
        &mut self,
        name: &str,
        args: &Value,
        person: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Update, String> {
        match name {
            "space.close" => {
                let Some(id) = Self::string_arg(args, "id").or_else(|| self.model.active.clone())
                else {
                    return Err("no space to close".into());
                };
                let Some(p) = self.model.space(&id) else {
                    return Err(format!("no space {id:?}"));
                };
                if person && self.layout_name == "main" {
                    if self.ask_close(name, &id, args, window, cx)? {
                        return Ok(Update::Handled);
                    }
                } else if args.get("confirmed").and_then(Value::as_bool) != Some(true) {
                    if !person {
                        return Err("space.close ends its terminals: pass confirmed: true".into());
                    }
                    let panes: usize = p.tabs.iter().map(|c| c.root.panes().len()).sum();
                    let detail = format!(
                        "{} \u{2014} {} tabs, {} terminals",
                        self.model.space_name(p, &home()),
                        p.tabs.len(),
                        panes
                    );
                    self.confirm(
                        "Close space?",
                        &detail,
                        "space.close",
                        json!({ "id": id, "confirmed": true }),
                        window,
                        cx,
                    );
                    return Ok(Update::Handled);
                }
                let closed = self.closed_layout(person, args, name, &id);
                let addrs = self.model.remove_space(&id);
                self.history.push(format!("Closed space · {id}"), None);
                self.close_terminals(addrs, closed, cx);
            }
            "space.rename" => {
                let Some(id) = Self::string_arg(args, "id").or_else(|| self.model.active.clone())
                else {
                    return Err("no space to rename".into());
                };
                let Some(name) = Self::text_arg(args, "name") else {
                    return Err("space.rename needs name (empty: automatic)".into());
                };
                let Some(p) = self.model.space_mut(&id) else {
                    return Err(format!("no space {id:?}"));
                };
                let before = std::mem::replace(&mut p.name, name.trim().to_owned());
                if p.name != before {
                    self.history.push(
                        format!("Rename session · {id} · {}", p.name),
                        Some(history::Undo::RenameSpace {
                            id,
                            machine: p.machine.clone(),
                            before,
                            after: p.name.clone(),
                        }),
                    );
                }
            }
            "space.move" => {
                let (Some(id), Some(i)) = (
                    Self::text_arg(args, "id"),
                    args.get("index").and_then(Value::as_u64),
                ) else {
                    return Err("space.move needs id and index".into());
                };
                let before = history::spaces(&self.model);
                if !self.model.move_space(id, i as usize) {
                    return Err(format!("no space {id:?}"));
                }
                let after = history::spaces(&self.model);
                if before != after
                    && let Some(index) = before.iter().position(|(space, _)| space == id)
                {
                    self.history.push(
                        format!("Move session · {id}"),
                        Some(history::Undo::MoveSpace {
                            id: id.to_owned(),
                            index: index + 1,
                            after,
                        }),
                    );
                }
            }
            "space.select" => {
                let id = Self::string_arg(args, "id").or_else(|| {
                    let i = args.get("index").and_then(Value::as_u64)? as usize;
                    self.model
                        .spaces
                        .get(i.checked_sub(1)?)
                        .map(|p| p.id.clone())
                });
                match id.filter(|id| self.model.space(id).is_some()) {
                    Some(id) => self.model.active = Some(id),
                    None => return Err("no such space".into()),
                }
                // A failed lookup must not move the outline off a saved header.
                if person && mods::whistle_owner().is_some() {
                    mods::set_shared("nix-whistle.project".into(), Value::Null);
                }
            }
            "space.next" | "space.prev" => {
                let n = self.model.spaces.len();
                if let Some(i) = self.model.active_index().filter(|_| n > 0) {
                    let j = if name == "space.next" {
                        (i + 1) % n
                    } else {
                        (i + n - 1) % n
                    };
                    self.model.active = Some(self.model.spaces[j].id.clone());
                    if person && mods::whistle_owner().is_some() {
                        mods::set_shared("nix-whistle.project".into(), Value::Null);
                    }
                }
            }
            _ => return Err(format!("unhandled command {name:?}")),
        }
        Ok(Update::Sync)
    }
}
