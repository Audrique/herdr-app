mod dialogs;
mod dispatch;
mod requests;
mod tabs;

use super::*;

pub(in crate::window) fn needs_model_pane(name: &str, args: &Value) -> bool {
    match name {
        "pane.split" | "pane.close" | "pane.zoom" | "pane.swap" | "pane.rename" | "pane.resize"
        | "terminal.show" => AppWindow::arg(args, "pane").is_none(),
        "pane.go" => true,
        "terminal.open" | "terminal.keep" => {
            matches!(AppWindow::arg(args, "place"), Some("right" | "down"))
        }
        _ => false,
    }
}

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

pub(in crate::window) fn fill_ids(n: &mut Node, m: &mut Model) {
    n.fill_ids(&mut || m.fresh_id("n"));
}

impl AppWindow {
    pub(in crate::window) fn argv(args: &Value) -> Option<Vec<String>> {
        args.get("argv")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    pub(in crate::window) fn arg<'a>(args: &'a Value, k: &str) -> Option<&'a str> {
        args.get(k).and_then(Value::as_str)
    }

    pub(in crate::window) fn owned(args: &Value, k: &str) -> Option<String> {
        Self::arg(args, k).map(str::to_owned)
    }

    /// Whether a new space or tab is shown: `focus`, true when omitted; None when it isn't a boolean.
    pub(in crate::window) fn focus(args: &Value) -> Option<bool> {
        match args.get("focus") {
            None | Some(Value::Null) => Some(true),
            Some(v) => v.as_bool(),
        }
    }

    pub(in crate::window) fn answer(&mut self, r: Result<Value, String>) {
        if let Err(e) = &r {
            tracing::warn!("{e}");
        }
        self.reply = Some(r.unwrap_or_else(|e| json!({ "error": e })));
    }

    pub(in crate::window) fn fail(&mut self, message: impl Into<String>) {
        self.answer(Err(message.into()));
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
        let spec = json!({"kind":"toast", "notification":{"title":format!("{name} failed"),"body":error,"level":"error"}});
        self.open_overlay(mods::new_overlay_id(), spec, window, cx);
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
        reply: &mut Option<std::sync::mpsc::Sender<Value>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Value {
        use crate::commands::{self, Invocation};
        let (command, mut args) = match commands::invocation(name, args) {
            Ok(Invocation::Desktop(command, args)) => (command, args),
            Ok(Invocation::Mod(module, method)) if mods::send_command(module, method) => {
                return json!({ "ok": true });
            }
            Ok(Invocation::Mod(..)) => {
                tracing::warn!("unknown command {name:?}");
                return json!({ "error": commands::unknown(name) });
            }
            Err(error) => return json!({ "error": error }),
        };
        let name = command.name;
        // pane.go from a mod block starts at the block, not at the terminal block focused before it.
        if terminal_block(self.shown_chrome(), self.focused_pane.as_deref()).is_some()
            && needs_model_pane(name, &args)
            && !(name == "pane.go" && self.focused_block.is_some())
        {
            return json!({ "error": "a terminal layout block is focused, not a pane; focus a pane or pass an explicit pane id" });
        }
        if let Some(arg) = crate::commands::missing(command, &args) {
            return json!({ "error": format!("{name} needs {arg}") });
        }
        if name == "browser.open" {
            if !person {
                return json!({"error":"Open the persistent browser from the Browser panel."});
            }
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            return match self.open_browser(window, cx) {
                Ok(()) => json!({"ok":true}),
                Err(error) => json!({"error":error}),
            };
            #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
            return json!({"error":"The persistent browser needs Linux X11, macOS or Windows."});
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
        if matches!(
            name,
            "space.new"
                | "space.close"
                | "space.rename"
                | "space.move"
                | "tab.new"
                | "tab.close"
                | "tab.rename"
                | "tab.move"
                | "pane.split"
                | "pane.close"
                | "pane.swap"
                | "pane.rename"
                | "pane.resize"
                | "terminal.keep"
                | "terminal.park"
        ) {
            let node = ["id", "space", "pane"]
                .into_iter()
                .find_map(|k| Self::arg(&args, k));
            let target = node
                .and_then(|id| self.model.space(id).or_else(|| self.model.space_of(id)))
                .or_else(|| self.model.active_space());
            let machine = if name == "space.new" {
                Self::arg(&args, "machine")
            } else if name == "terminal.park" {
                Self::arg(&args, "terminal").and_then(|a| a.split_once('/').map(|(m, _)| m))
            } else {
                target.and_then(|s| s.machine.as_deref())
            };
            if let Err(error) = self.require_document(machine) {
                return json!({"error":error});
            }
        }
        if name == "layout.resize"
            && let Some(space) = Self::arg(&args, "id").and_then(|id| self.model.space_of(id))
            && let Err(error) = self.require_document(space.machine.as_deref())
        {
            return json!({"error":error});
        }
        match self.prepare_launch(name, &args, person, window) {
            Ok(Some(launch)) => {
                if let Err(error) = self.require_document(launch.machine.as_deref()) {
                    return json!({"error": error});
                }
                let mut launch = launch;
                let project = if name == "space.new" {
                    match LaunchSequence::prepare(&args, &mut launch) {
                        Ok(project) => project,
                        Err(error) => return json!({"error": error}),
                    }
                } else {
                    None
                };
                self.start_launch(launch, name, reply.take(), project, window, cx);
                return json!({"ok": true});
            }
            Ok(None) => {}
            Err(error) => return json!({"error": error}),
        }
        self.reply = None;
        self.dispatch(name, &args, person, window, cx);
        self.flush_documents(false, window, cx);
        self.reply.take().unwrap_or_else(|| json!({ "ok": true }))
    }

    pub(in crate::window) fn split_axis(args: &Value) -> Result<Axis, String> {
        match Self::arg(args, "direction") {
            Some("right") => Ok(Axis::Row),
            Some("down") => Ok(Axis::Column),
            other => Err(format!(
                "pane.split direction is \"right\" or \"down\", not {other:?}"
            )),
        }
    }

    pub(in crate::window) const AGENT_NAME_LABEL: &str = "herdr.agent_name";
}
