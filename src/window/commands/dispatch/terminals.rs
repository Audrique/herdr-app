use super::Update;
use crate::terminal::TerminalView;
use crate::window::AppWindow;
use gpui::*;
use serde_json::{Value, json};

impl AppWindow {
    fn input_target(
        &self,
        args: &Value,
        purpose: &str,
        window: &Window,
        cx: &App,
    ) -> Result<Entity<TerminalView>, String> {
        if let Some(address) = Self::text_arg(args, "terminal") {
            return self.shown_terminal_view(address, window, cx);
        }
        self.focused_terminal(window, cx)
            .map(|term| term.view.clone())
            .ok_or_else(|| format!("no focused terminal to {purpose}"))
    }

    pub(super) fn terminal_command(
        &mut self,
        name: &str,
        args: &Value,
        person: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Update, String> {
        match name {
            "terminal.keep" => {
                let r = self.keep_terminal(
                    Self::text_arg(args, "terminal").unwrap_or_default(),
                    Self::text_arg(args, "place").unwrap_or("tab"),
                    window,
                    cx,
                );
                return r.map(Update::SyncWithReply);
            }
            "terminal.park" => {
                let r = self.park_terminal(
                    Self::text_arg(args, "terminal").unwrap_or_default(),
                    window,
                    cx,
                );
                return r.map(Update::SyncWithReply);
            }
            "terminal.right_click" => {
                let to = match Self::text_arg(args, "to") {
                    Some("program") => "program",
                    Some("menu") => "",
                    other => {
                        return Err(format!(
                            "terminal.right_click to is \"program\" or \"menu\", not {other:?}"
                        ));
                    }
                };
                let t = Self::string_arg(args, "terminal")
                    .or_else(|| self.focused_terminal(window, cx).map(|t| t.address.clone()));
                let Some(t) = t.filter(|t| self.inventory.live.contains_key(t)) else {
                    return Err("no such running terminal".into());
                };
                // Off the UI thread: a terminal on a slow machine answers late.
                let core = self.core.clone();
                let params = json!({ "terminal": t, "labels": { "herdr.right-click": to } });
                cx.background_executor()
                    .spawn(async move {
                        if let Err(e) = core.call("terminal.label", params) {
                            tracing::warn!("right-click label: {e:#}");
                        }
                    })
                    .detach();
            }
            "terminal.pin" => {
                let Some(pinned) = args.get("pinned").and_then(Value::as_bool) else {
                    return Err("terminal.pin pinned is true or false".into());
                };
                let t = Self::text_arg(args, "terminal")
                    .unwrap_or_default()
                    .to_owned();
                if !self.inventory.live.contains_key(&t) {
                    return Err(format!("no running terminal {t:?}"));
                }
                self.change_agent_label(
                    &t,
                    "herdr.pinned",
                    if pinned { "1" } else { "" },
                    None,
                    window,
                    cx,
                );
            }
            "terminal.kill" => {
                let t = Self::text_arg(args, "terminal").unwrap_or_default();
                if !self.inventory.live.contains_key(t) {
                    return Err(format!("no running terminal {t:?}"));
                }
                let include_placed = match args.get("include_placed") {
                    None | Some(Value::Null) => false,
                    Some(Value::Bool(include)) => *include,
                    _ => return Err("terminal.kill include_placed is true or false".into()),
                };
                // A mod's run() may also be unattended cleanup. Only prompt when
                // the caller explicitly requests review, as the Agents list does.
                let review = match &args["confirmed"] {
                    Value::Null | Value::Bool(true) => None,
                    value @ (Value::Bool(false) | Value::Array(_)) if person => Some(value),
                    _ => {
                        return Err(
                            "terminal.kill needs confirmed: true or no confirmed argument".into(),
                        );
                    }
                };
                self.kill_tree(t, include_placed, review, window, cx)?;
            }
            "terminal.peek" => {
                let t = Self::text_arg(args, "terminal").unwrap_or_default();
                if !self.inventory.live.contains_key(t) {
                    return Err(format!("no running terminal {t:?}"));
                }
                self.peek_terminal(t, window, cx);
            }
            "terminal.show" => {
                let pane = Self::string_arg(args, "pane").or_else(|| self.model.focused_pane());
                let target = Self::text_arg(args, "terminal")
                    .filter(|t| self.inventory.live.contains_key(*t))
                    .map(str::to_owned);
                if let Some(p) = pane {
                    match target {
                        // One with a pane of its own is shown there.
                        Some(t) if let Some(own) = self.model.pane_of(&t) => {
                            self.swapped.remove(&p);
                            self.model.focus_pane(&own);
                        }
                        Some(t) => {
                            self.swapped.insert(p.clone(), t);
                            self.model.focus_pane(&p);
                        }
                        None => {
                            self.swapped.remove(&p);
                        }
                    }
                    self.focused_pane = None;
                }
            }
            "terminal.send_key" => {
                let Some(keys) = Self::text_arg(args, "keys") else {
                    return Err("terminal.send_key keys must be a string".into());
                };
                self.input_target(args, "send a key to", window, cx)?
                    .update(cx, |view, cx| view.send_key(keys, cx))?;
                return Ok(Update::Handled);
            }
            "terminal.search" => {
                let Some(t) = self.focused_terminal(window, cx) else {
                    return Err("no focused terminal to search".into());
                };
                let outline = self.pane_style().and_then(|frame| {
                    Some((
                        frame.border.as_ref()?.width,
                        frame.selection_outline.clone()?,
                    ))
                });
                t.view.update(cx, |view, cx| {
                    view.open_search(outline, window, cx);
                });
                return Ok(Update::Handled);
            }
            "terminal.copy" | "terminal.paste" | "terminal.paste_image" => {
                if let Some(t) = self.focused_terminal(window, cx) {
                    t.view.update(cx, |v, cx| match name {
                        "terminal.paste" => v.paste(cx),
                        "terminal.paste_image" => v.paste_image(cx),
                        // A command, not a key: copy and leave the selection.
                        _ => {
                            let _ = v.copy(cx);
                        }
                    });
                }
                return Ok(Update::Handled);
            }
            "terminal.select_all" => {
                self.input_target(args, "select", window, cx)?
                    .update(cx, |view, cx| view.select_all(cx));
                return Ok(Update::Handled);
            }
            "terminal.select" | "terminal.adjust_selection" | "terminal.clear_selection" => {
                self.input_target(args, "select", window, cx)?
                    .update(cx, |view, cx| view.selection_command(name, args, cx))?;
            }
            "terminal.scroll" => {
                self.scroll_terminal(args, window, cx)?;
            }
            _ => return Err(format!("unhandled command {name:?}")),
        }
        Ok(Update::Sync)
    }
}
