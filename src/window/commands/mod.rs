mod dialogs;
mod dispatch;
mod mod_panes;
mod requests;

use crate::commands::Document;
use crate::layout::Axis;
use crate::model::Model;

use crate::window::AppWindow;
use crate::window::input::terminal_block;
use gpui::*;
use serde_json::{Value, json};

pub(in crate::window) fn new_space_machine(
    args: &Value,
    person: bool,
    model: &Model,
) -> Option<String> {
    args.get("machine")
        .and_then(Value::as_str)
        .or_else(|| {
            if person {
                model.active_space().and_then(|s| s.machine.as_deref())
            } else {
                None
            }
        })
        .filter(|m| !m.is_empty())
        .map(str::to_owned)
}

impl AppWindow {
    pub(in crate::window) fn command_argv(args: &Value) -> Option<Vec<String>> {
        args.get("argv")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    pub(in crate::window) fn text_arg<'a>(args: &'a Value, k: &str) -> Option<&'a str> {
        args.get(k).and_then(Value::as_str)
    }

    pub(in crate::window) fn string_arg(args: &Value, k: &str) -> Option<String> {
        Self::text_arg(args, k).map(str::to_owned)
    }

    /// Whether a new space or tab is shown: `focus`, true when omitted; None when it isn't a boolean.
    pub(in crate::window) fn focus_requested(args: &Value) -> Option<bool> {
        match args.get("focus") {
            None | Some(Value::Null) => Some(true),
            Some(v) => v.as_bool(),
        }
    }

    /// Runs a command for the person (keys, clicks, menus, mods): a missing
    /// name is asked for.
    pub(in crate::window) fn run(
        &mut self,
        name: &str,
        args: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A click or key has nobody to read the reply: show why it failed.
        if let Some(error) = self
            .run_as(name, args, true, window, cx)
            .get("error")
            .and_then(Value::as_str)
        {
            self.command_error(name, error, window, cx);
        }
    }

    pub(in crate::window) fn command_error(
        &mut self,
        name: &str,
        error: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.error_notice(&format!("{name} failed"), error, window, cx);
    }

    /// Runs a command and says what it made or why not. Scripts and agents
    /// (`person: false`) never get a dialog: a missing argument is an error.
    pub(in crate::window) fn run_as(
        &mut self,
        name: &str,
        args: Value,
        person: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Value {
        self.run_command(name, args, person, &mut None, window, cx)
    }

    pub(in crate::window) fn run_command(
        &mut self,
        name: &str,
        args: Value,
        person: bool,
        reply: &mut Option<crate::mods::ControlReply>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Value {
        use crate::commands::{self, Invocation};
        let (command, mut args) = match commands::invocation(name, args) {
            Ok(Invocation::Desktop(command, args)) => (command, args),
            Ok(Invocation::Mod(module, method)) if self.send_mod_command(module, method) => {
                return json!({ "ok": true });
            }
            Ok(Invocation::Mod(..)) => {
                tracing::warn!("unknown command {name:?}");
                return json!({ "error": commands::unknown(name) });
            }
            Err(error) => return json!({ "error": error }),
        };
        let name = command.name;
        if terminal_block(self.shown_chrome(), self.focused_pane.as_deref()).is_some()
            && command.needs_model_pane(&args, self.focused_block.is_some())
        {
            return json!({ "error": "a terminal layout block is focused, not a pane; focus a pane or pass an explicit pane id" });
        }
        if let Some(arg) = crate::commands::missing(command, &args) {
            return json!({ "error": format!("{name} needs {arg}") });
        }
        if name.starts_with("prs.") {
            if reply.is_none() {
                return json!({"error":"Use the Desktop CLI for structured PR requests."});
            }
            // Hidden utility views mount lazily. Instantiate the exact
            // retained slot without selecting it or revealing the panel.
            if !self.copies.contains_key("prs")
                && let Some(inst) = self
                    .mod_slots(crate::window::views::slots::Copies::Retained)
                    .remove("prs")
                    .filter(|inst| inst.name == "prs")
            {
                let copy = self.load_mod_copy(inst, window, cx);
                self.copies.insert("prs".into(), copy);
            }
            let Some(copy) = self
                .copies
                .get("prs")
                .filter(|copy| copy.inst.name == "prs" && copy.error().is_none())
                .and_then(|copy| copy.mount.as_ref().ok())
            else {
                return json!({"error":"The PR utility is unavailable in this layout."});
            };
            if let Some(reply) = reply.take() {
                copy.handle.request(name, args, reply);
            }
            return Value::Null;
        }
        if name == "browser.open" {
            if !person {
                return json!({"error":"Use the Browser panel to open a page."});
            }
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            return match self.open_browser(window, cx) {
                Ok(()) => json!({"ok":true}),
                Err(error) => json!({"error":error}),
            };
            #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
            return json!({"error":"Browser needs Linux X11, macOS or Windows."});
        }
        if person && name.ends_with(".rename") && args.get("name").is_none_or(Value::is_null) {
            self.ask_name(name, args, window, cx);
            return json!({ "asked": "name" });
        }
        if name == "space.new" {
            let machine = new_space_machine(&args, person, &self.model);
            if !args.is_object() {
                args = json!({});
            }
            args["machine"] = json!(machine);
        }
        if let Some(target) = command.document
            && let Err(error) = self.check_document_target(target, &args)
        {
            return json!({"error":error});
        }
        match self.prepare_launch(name, &args, person, window) {
            Ok(Some(launch)) => {
                self.start_launch(
                    launch,
                    name,
                    reply.take().map(|reply| reply.channel),
                    window,
                    cx,
                );
                return json!({"ok": true});
            }
            Ok(None) => {}
            Err(error) => return json!({"error": error}),
        }
        let result = self.dispatch(name, &args, person, window, cx);
        self.flush_documents(false, window, cx);
        result.unwrap_or_else(|error| {
            tracing::warn!("{error}");
            json!({ "error": error })
        })
    }

    fn check_document_target(&self, target: Document, args: &Value) -> Result<(), String> {
        let machine = match target {
            Document::NewSpace => Self::text_arg(args, "machine"),
            Document::ParkedTerminal => Self::text_arg(args, "terminal")
                .and_then(|address| address.split_once('/').map(|(machine, _)| machine)),
            Document::TargetSpace => ["id", "space", "pane"]
                .into_iter()
                .find_map(|key| Self::text_arg(args, key))
                .and_then(|id| self.model.space(id).or_else(|| self.model.space_of(id)))
                .or_else(|| self.model.active_space())
                .and_then(|space| space.machine.as_deref()),
            Document::LayoutNode => {
                let Some(space) = Self::text_arg(args, "id").and_then(|id| self.model.space_of(id))
                else {
                    return Ok(());
                };
                space.machine.as_deref()
            }
        };
        self.require_document(machine)
    }

    pub(in crate::window) fn split_axis(args: &Value) -> Result<Axis, String> {
        match Self::text_arg(args, "direction") {
            Some("right") => Ok(Axis::Row),
            Some("down") => Ok(Axis::Column),
            other => Err(format!(
                "pane.split direction is \"right\" or \"down\", not {other:?}"
            )),
        }
    }

    pub(in crate::window) const AGENT_NAME_LABEL: &str = "herdr.agent_name";
}
