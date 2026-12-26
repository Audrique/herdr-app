//! Plan against the current window, run on the originating Core, then validate
//! the destination again before placing a terminal or advancing a saved session.
use super::project::{self, LaunchSequence};
use crate::window::{AppWindow, home};
use crate::{
    core::Core,
    layout::{Axis, Content, Node},
    model::Tab,
    mods,
};
use gpui::{Context, Window};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

#[derive(Default)]
pub(in crate::window) struct TabSpec<'a> {
    pub name: &'a str,
    pub folder: Option<String>,
    pub argv: Option<Vec<String>>,
    pub task: Option<&'a str>,
    pub focus: bool,
}

pub(in crate::window) enum LaunchTarget {
    Space { name: String, tab_name: String },
    Tab { name: String },
    Split { target: String, axis: Axis },
}

pub(in crate::window) struct TerminalLaunch {
    pub(in crate::window) target: LaunchTarget,
    pub(in crate::window) machine: Option<String>,
    space: String,
    tab: String,
    pub(in crate::window) pane: String,
    pub(in crate::window) focus: bool,
    pub(in crate::window) argv: Option<Vec<String>>,
    cwd: String,
    follow: bool,
    pub(in crate::window) size: Option<(u16, u16)>,
}

pub(in crate::window) struct FreshLaunch<'a> {
    pub(in crate::window) pane: &'a str,
    pub(in crate::window) address: &'a str,
    pub(in crate::window) size: Option<(u16, u16)>,
}

#[derive(Default, PartialEq)]
struct LaunchView {
    space: Option<String>,
    tab: Option<String>,
    pane: Option<String>,
    block: Option<String>,
}

#[derive(Default)]
pub(in crate::window) struct Launches {
    // Core can report a terminal before it replies to terminal.run.
    pub(in crate::window) pending: HashSet<String>,
    view: LaunchView,
    revision: u64,
}

impl Launches {
    pub(in crate::window) fn owns(&self, record: &Value) -> bool {
        record
            .pointer("/labels/herdr.launch")
            .and_then(Value::as_str)
            .is_some_and(|id| self.pending.contains(id))
    }

    fn track(&mut self, view: LaunchView) {
        if self.view != view {
            self.view = view;
            self.revision += 1;
        }
    }

    fn begin(&mut self, launch: &TerminalLaunch, view: LaunchView) -> u64 {
        self.track(view);
        if launch.focus {
            self.revision += 1;
        }
        self.pending.insert(launch.pane.clone());
        self.revision
    }
}

struct PendingLaunch {
    name: String,
    reply: Option<std::sync::mpsc::Sender<Value>>,
    sequence: Option<LaunchSequence>,
    generation: u64,
    revision: u64,
    reopening: bool,
    previous_header: Option<Value>,
}

struct StartedTerminal {
    origin: Arc<Core>,
    address: String,
    cwd: String,
}

impl StartedTerminal {
    // Cleanup must never address a replacement Core, even after the window disappears.
    fn discard(&self, executor: &gpui::BackgroundExecutor) {
        let core = self.origin.clone();
        let address = self.address.clone();
        executor
            .spawn(async move {
                if let Err(error) = core.kill(&address) {
                    tracing::warn!(
                        "cannot retire {address} after losing its window or connection: {error:#}"
                    );
                }
            })
            .detach();
    }
}

impl TerminalLaunch {
    fn run(
        &self,
        core: Arc<Core>,
        display: Value,
        check: Option<super::reopen::Check>,
        saved_session: bool,
    ) -> Result<StartedTerminal, String> {
        if let Some(check) = check {
            check.verify(&core)?;
        }
        let on = self.machine.as_deref();
        let argv = self.argv.as_deref().unwrap_or_default();
        let labels = json!({
            "herdr.space": crate::model::local_id(&self.space, on),
            "herdr.tab": crate::model::local_id(&self.tab, on),
            "herdr.seen": "0",
            "herdr.launch": self.pane,
        });
        let (address, cwd) = run_following_folder(self.cwd.clone(), self.follow, on, |cwd| {
            let run =
                |argv, cwd| core.run(argv, cwd, labels.clone(), on, self.size, display.clone());
            match run(argv.to_vec(), cwd.clone()) {
                // A machine without sh may have PowerShell instead.
                Err(e)
                    if on.is_some()
                        && argv.first().map(String::as_str) == Some("sh")
                        && crate::core::error_kind(&e) == Some("spawn_failed")
                        && format!("{e:#}").contains("not found") =>
                {
                    run(AppWindow::powershell_argv(argv), cwd)
                }
                result => result,
            }
        })
        .map_err(|e| {
            // Core's spawn error can name the shell even when only the cwd is missing.
            if saved_session
                && on.is_none()
                && crate::platform::wsl::active().is_none()
                && let Some(message) = project::folder_error(&self.cwd)
            {
                return message;
            }
            format!("cannot start a terminal: {e:#}")
        })?;
        Ok(StartedTerminal {
            origin: core,
            address,
            cwd,
        })
    }
}

impl AppWindow {
    fn launch_view(&self) -> LaunchView {
        LaunchView {
            space: self.model.active.clone(),
            tab: self.model.active_tab().map(|tab| tab.id.clone()),
            pane: self.focused_pane.clone(),
            block: self.focused_block.clone(),
        }
    }

    pub(in crate::window) fn track_launch_view(&mut self) {
        if !self.launches.pending.is_empty() {
            self.launches.track(self.launch_view());
        }
    }
    pub(in crate::window) fn start_launch(
        &mut self,
        launch: TerminalLaunch,
        name: &str,
        reply: Option<std::sync::mpsc::Sender<Value>>,
        mut sequence: Option<LaunchSequence>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let revision = self.launches.begin(&launch, self.launch_view());
        let generation = self.core_generation;
        let core = self.core.clone();
        let display = crate::terminal::initial_display(window);
        let name = name.to_owned();
        let saved_session = sequence.as_ref().is_some_and(|s| s.project.is_some());
        let check = sequence.as_mut().and_then(LaunchSequence::reopen_check);
        // A native New session or Reopen can land outside the selected Space.
        // Retire its header only on a successful, still-focused launch.
        let reopening = check.is_some() && launch.focus;
        let previous_header = (launch.focus
            && (reopening
                || (!saved_session && matches!(launch.target, LaunchTarget::Space { .. })))
            && mods::whistle_owner().is_some())
        .then(|| mods::shared("nix-whistle.project"))
        .flatten();

        let mut pending = PendingLaunch {
            name,
            reply,
            sequence,
            generation,
            revision,
            reopening,
            previous_header,
        };
        let job = cx.background_executor().spawn(async move {
            let result = launch.run(core, display, check, saved_session);
            (launch, result)
        });
        cx.spawn_in(window,async move |this,cx| {
            let (launch,started)=job.await;
            let response=this.update_in(cx,|this,window,cx| {
                this.launches.pending.remove(&launch.pane);
                let result = started.as_ref().map_err(Clone::clone)
                    .and_then(|terminal| this.finish_launch(launch, terminal, &mut pending, window, cx));
                result.map_err(|error| {
                    // Once the first pane commits, retrying the plan may run commands twice.
                    let (title, message)=match pending.sequence.as_ref().filter(|s|s.reply.is_some()) {
                        Some(s)=>{
                            let (tab,pane)=s.position;
                            ("Session setup",format!("Session started, but tab {tab}, pane {pane} failed. Earlier panes were left running. {error}"))
                        }
                        None=>(pending.name.as_str(),error),
                    };
                    tracing::warn!("{} failed: {message}",pending.name);
                    if pending.reply.is_none() && !this.draining {
                        this.command_error(title,&message,window,cx);
                    }
                    message
                })
            }).unwrap_or_else(|_| {
                if let Ok(terminal)=started {
                    terminal.discard(cx.background_executor());
                }
                Err("the window closed during launch".into())
            });
            if let Some(reply)=pending.reply {
                let _=reply.send(response.unwrap_or_else(|error|json!({"error":error})));
            }
        }).detach();
    }

    fn finish_launch(
        &mut self,
        launch: TerminalLaunch,
        started: &StartedTerminal,
        pending: &mut PendingLaunch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        if pending.generation != self.core_generation || self.draining {
            started.discard(cx.background_executor());
            return Err("the core connection changed during launch".into());
        }

        self.launches.track(self.launch_view());
        let same_view = pending.revision == self.launches.revision;
        let space = launch.space.clone();
        let pane = launch.pane.clone();
        let size = launch.size;
        let new_space = matches!(launch.target, LaunchTarget::Space { .. });
        // Snapshot at commit so undo preserves edits made during the Core call.
        let before = if new_space || pending.sequence.is_some() {
            None
        } else {
            let target = match &launch.target {
                LaunchTarget::Split { target, .. } => Some(target.clone()),
                _ => None,
            };
            self.model.space(&space).cloned().map(|old| (old, target))
        };
        let address = &started.address;
        let value = self
            .commit_launch(launch, address, &started.cwd, same_view)
            .inspect_err(|_| {
                if self.model.pane_of(address).is_none() {
                    self.kill_terminals(vec![address.clone()], None, cx);
                }
            })?;
        // A reopened split can belong to a different tab than the active one.
        if pending.reopening && same_view {
            self.model.focus_pane(&pane);
        }
        if pending.previous_header.is_some()
            && same_view
            && self.model.active.as_ref() == Some(&space)
            && mods::shared("nix-whistle.project") == pending.previous_header
        {
            mods::set_shared("nix-whistle.project".into(), Value::Null);
        }
        if let Some((old, target)) = before {
            self.history.record(
                &pending.name,
                old,
                &self.model,
                target.as_deref(),
                &self.inventory.live,
            );
        } else if new_space {
            self.history
                .push(format!("New session · {space} · processes started"), None);
        }

        if let Some(session) = &mut pending.sequence
            && session.reply.is_none()
        {
            if new_space {
                session.restore_session(self.model.space_mut(&space).expect("just created"));
            }
            session.reply = Some(value.clone());
        }
        let fresh = FreshLaunch {
            pane: &pane,
            address,
            size,
        };
        self.sync_with_launch(Some(fresh), window, cx);
        self.flush_documents(false, window, cx);
        let Some(sequence) = &mut pending.sequence else {
            return Ok(value);
        };
        let reply = sequence.reply.clone().expect("first pane committed");
        if let Some(next) = sequence.next(self, &space, pane, window)? {
            self.start_launch(
                next,
                &pending.name,
                pending.reply.take(),
                pending.sequence.take(),
                window,
                cx,
            );
        }
        Ok(reply)
    }

    fn commit_launch(
        &mut self,
        launch: TerminalLaunch,
        address: &str,
        cwd: &str,
        same_view: bool,
    ) -> Result<Value, String> {
        let TerminalLaunch {
            target,
            machine,
            space,
            tab,
            pane,
            focus,
            ..
        } = launch;
        self.require_document(machine.as_deref())?;
        if self.model.pane_of(address).is_some() {
            return Err("the terminal was already placed during launch".into());
        }
        let focus = focus && same_view;
        let result = match target {
            LaunchTarget::Space { name, tab_name } => {
                let first_tab = Tab::new(&tab, &tab_name, &pane, address);
                if focus {
                    self.model.add_space(&space, &name, cwd, first_tab)
                } else {
                    self.model.add_space_unshown(&space, &name, cwd, first_tab)
                }
                if let Some(new_space) = self.model.space_mut(&space) {
                    new_space.machine = machine;
                }
                json!({ "space": space, "tab": tab, "terminal": address })
            }
            LaunchTarget::Tab { name } => {
                if self
                    .model
                    .space(&space)
                    .is_none_or(|s| s.machine != machine)
                {
                    return Err("the target space changed during launch".into());
                }
                self.add_new_tab(&space, Tab::new(&tab, &name, &pane, address), focus);
                json!({ "space": space, "tab": tab, "terminal": address })
            }
            LaunchTarget::Split { target, axis } => {
                let Some(target_space) = self.model.space_of(&target).filter(|s| s.id == space)
                else {
                    return Err("the target pane changed during launch".into());
                };
                self.require_document(target_space.machine.as_deref())?;
                if self.model.tab_of(&target).is_none_or(|t| t.id != tab)
                    || self.split_machine(self.model.address_of(&target).as_deref(), &space)
                        != machine
                {
                    return Err("the target pane changed during launch".into());
                }
                let split = if focus {
                    self.model.split(&target, axis, &pane, address)
                } else {
                    self.model
                        .split_terminal_unfocused(&target, axis, &pane, address)
                };
                if !split {
                    return Err("the target pane changed during launch".into());
                }
                json!({ "pane": pane, "terminal": address })
            }
        };
        self.inventory
            .born
            .borrow_mut()
            .insert(address.to_owned(), Instant::now());
        // Follow the launch folder until the first live folder report arrives.
        if !cwd.is_empty() {
            self.directories
                .cwds
                .insert(address.to_owned(), cwd.to_owned());
        }
        Ok(result)
    }

    /// The PowerShell form of a remote agent start (`agent_argv`): the program,
    /// then a shell that stays.
    fn powershell_argv(sh: &[String]) -> Vec<String> {
        let cmd = sh.get(4..).unwrap_or_default();
        vec![
            "powershell.exe".into(),
            "-NoLogo".into(),
            "-NoExit".into(),
            "-Command".into(),
            crate::workspace::programs::powershell_line(cmd),
        ]
    }

    /// An agent with its first message, in a shell that stays when the agent exits
    /// (on another machine: that machine's shell).
    pub(in crate::window) fn agent_argv(
        argv: Option<Vec<String>>,
        task: Option<&str>,
        on: Option<&str>,
    ) -> Option<Vec<String>> {
        let task = task.map(str::trim).filter(|t| !t.is_empty());
        argv.filter(|a| !a.is_empty()).map(|mut cmd| {
            cmd.extend(task.map(str::to_owned));
            if on.is_some() {
                return crate::core::remote_shell::launch(cmd);
            }
            let sh = crate::core::exec::shell();
            if cfg!(windows) && crate::platform::wsl::active().is_none() {
                // PowerShell has no `-ic`: run it, then stay. `&` finds npm's `.cmd` shims too.
                return vec![
                    sh,
                    "-NoExit".into(),
                    "-Command".into(),
                    crate::workspace::programs::powershell_line(&cmd),
                ];
            }
            // macOS and WSL terminal sessions load login profiles, including their PATH.
            unix_agent_argv(
                sh,
                cmd,
                cfg!(target_os = "macos") || crate::platform::wsl::active().is_some(),
            )
        })
    }

    pub(in crate::window) fn prepare_space(
        &mut self,
        name: &str,
        machine: Option<String>,
        spec: TabSpec<'_>,
        window: &Window,
    ) -> TerminalLaunch {
        let target = LaunchTarget::Space {
            name: name.trim().to_owned(),
            tab_name: spec.name.trim().to_owned(),
        };
        let space = self.model.fresh_id_on("sp", machine.as_deref());
        self.first_pane(target, space, machine, spec, window)
    }

    pub(in crate::window) fn prepare_tab(
        &mut self,
        space: Option<String>,
        spec: TabSpec<'_>,
        window: &Window,
    ) -> Result<TerminalLaunch, String> {
        let space = self.space_for_tab(space)?;
        let machine = self.machine_of(&space);
        let target = LaunchTarget::Tab {
            name: spec.name.trim().to_owned(),
        };
        Ok(self.first_pane(target, space, machine, spec, window))
    }

    fn first_pane(
        &mut self,
        target: LaunchTarget,
        space: String,
        machine: Option<String>,
        spec: TabSpec<'_>,
        window: &Window,
    ) -> TerminalLaunch {
        let on = machine.as_deref();
        let follow = spec.folder.is_none();
        let cwd = spec.folder.unwrap_or_else(|| {
            if matches!(target, LaunchTarget::Tab { .. }) {
                return self.folder_for(&space);
            }
            // Only inherit the focused folder on its own machine.
            self.model
                .focused_pane()
                .and_then(|p| self.model.address_of(&p))
                .filter(|a| a.split_once('/').map(|(m, _)| m) == on)
                .and_then(|a| self.directories.cwds.get(&a).cloned())
                .unwrap_or_else(|| if on.is_some() { String::new() } else { home() })
        });
        let tab = self.model.fresh_id_on("tb", on);
        let pane = self.model.fresh_id_on("p", on);
        let size = self.initial_size(&Tab::new(&tab, "", &pane, "").root, &pane, window);
        TerminalLaunch {
            target,
            argv: Self::agent_argv(spec.argv, spec.task, on),
            machine,
            space,
            tab,
            pane,
            focus: spec.focus,
            cwd,
            follow,
            size,
        }
    }

    fn split_machine(&self, address: Option<&str>, space: &str) -> Option<String> {
        address
            .and_then(|a| a.split_once('/').map(|(m, _)| m.to_owned()))
            .or_else(|| self.machine_of(space))
    }

    pub(in crate::window) fn prepare_split(
        &mut self,
        pane: Option<String>,
        axis: Axis,
        argv: Option<Vec<String>>,
        folder: Option<String>,
        window: &Window,
    ) -> Result<TerminalLaunch, String> {
        let target = pane
            .or_else(|| self.model.focused_pane())
            .ok_or("no pane to split")?;
        let (Some(p), Some(c)) = (self.model.space_of(&target), self.model.tab_of(&target)) else {
            return Err(format!("no pane {target:?}"));
        };
        let (space, ctx, fallback) = (p.id.clone(), c.id.clone(), p.folder.clone());
        let target_addr = self.model.address_of(&target);
        let follow = folder.is_none();
        let cwd = folder.unwrap_or_else(|| {
            target_addr
                .as_ref()
                .and_then(|a| self.directories.cwds.get(a).cloned())
                .unwrap_or(fallback)
        });
        // A split stays on the machine of the pane it splits (else its space's).
        let on = self.split_machine(target_addr.as_deref(), &space);
        let new = self.model.fresh_id_on("p", on.as_deref());
        let mut root = self.model.tab(&ctx).expect("target tab").root.clone();
        root.split(
            &target,
            axis,
            Node::block(
                new.clone(),
                Content::Terminal {
                    terminal: String::new(),
                },
            ),
            "initial-size".into(),
        );
        let size = self
            .model
            .active_tab()
            .filter(|tab| tab.id == ctx)
            .and_then(|_| self.initial_size(&root, &new, window));
        Ok(TerminalLaunch {
            target: LaunchTarget::Split { target, axis },
            machine: on,
            space,
            tab: ctx,
            pane: new,
            focus: true,
            argv,
            cwd,
            follow,
            size,
        })
    }

    pub(in crate::window) fn prepare_launch(
        &mut self,
        name: &str,
        args: &Value,
        person: bool,
        window: &Window,
    ) -> Result<Option<TerminalLaunch>, String> {
        let title = Self::text_arg(args, "name").unwrap_or_default();
        let tab_spec = |tab| -> Result<TabSpec<'_>, String> {
            Ok(TabSpec {
                name: tab,
                folder: Self::string_arg(args, "folder"),
                argv: Self::command_argv(args),
                task: Self::text_arg(args, "task"),
                focus: Self::focus_requested(args)
                    .ok_or_else(|| format!("{name} focus is true or false"))?,
            })
        };
        let launch = match name {
            "space.new" => {
                let machine = Self::string_arg(args, "machine").filter(|m| !m.is_empty());
                self.prepare_space(
                    title,
                    machine,
                    tab_spec(Self::text_arg(args, "tab").unwrap_or_default())?,
                    window,
                )
            }
            "tab.new" if Self::text_arg(args, "mod").is_none() => {
                let spec = tab_spec(title)?;
                if person && args.get("space").is_none() && self.model.active_space().is_none() {
                    self.prepare_space("", None, spec, window)
                } else {
                    self.prepare_tab(Self::string_arg(args, "space"), spec, window)?
                }
            }
            "pane.split" if Self::text_arg(args, "mod").is_none() => self.prepare_split(
                Self::string_arg(args, "pane"),
                Self::split_axis(args)?,
                Self::command_argv(args),
                None,
                window,
            )?,
            "terminal.open" => {
                let folder = Self::string_arg(args, "folder");
                let argv = Self::command_argv(args);
                match Self::text_arg(args, "place").unwrap_or("tab") {
                    "right" => self.prepare_split(None, Axis::Row, argv, folder, window)?,
                    "down" => self.prepare_split(None, Axis::Column, argv, folder, window)?,
                    _ => {
                        let title = Self::text_arg(args, "name")
                            .or_else(|| {
                                argv.as_ref()?
                                    .first()
                                    .map(|p| p.rsplit('/').next().unwrap_or(p))
                            })
                            .unwrap_or("shell")
                            .to_owned();
                        self.prepare_tab(
                            None,
                            TabSpec {
                                name: &title,
                                folder,
                                argv,
                                task: None,
                                focus: true,
                            },
                            window,
                        )?
                    }
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(launch))
    }
}

fn unix_agent_argv(sh: String, cmd: Vec<String>, login: bool) -> Vec<String> {
    let name = std::path::Path::new(&sh)
        .file_name()
        .and_then(|s| s.to_str());
    if !matches!(name, Some("sh" | "bash" | "zsh" | "dash" | "ksh" | "fish")) {
        // Other shells cannot parse our wrapper: sh uses the same runtime PATH as the
        // installed check (`programs::installed_here`), then the person's shell takes over.
        // Under WSL, keep the inherited guest PATH instead of exporting the Windows PATH.
        let path = if crate::platform::wsl::active().is_some() {
            String::new()
        } else {
            std::env::var("PATH")
                .map(|p| format!("PATH='{}' ", p.replace('\'', "'\\''")))
                .unwrap_or_default()
        };
        let mut run = vec![
            "/bin/sh".into(),
            "-c".into(),
            format!("{path}\"$@\"; exec \"$0\" -i"),
            sh,
        ];
        run.extend(cmd);
        return run;
    }
    let fish = name == Some("fish");
    let script = match (fish, login) {
        (true, true) => "command $argv[2..]; exec $argv[1] -li",
        (true, false) => "command $argv[2..]; exec $argv[1] -i",
        (false, true) => "\"$@\"; exec \"$0\" -li",
        (false, false) => "\"$@\"; exec \"$0\" -i",
    };
    let mut run = vec![
        sh.clone(),
        if login { "-lic" } else { "-ic" }.into(),
        script.into(),
        sh,
    ];
    run.extend(cmd);
    run
}

/// A failed implicit folder gets one retry in the machine's home, without local probes.
fn run_following_folder(
    mut folder: String,
    follow: bool,
    on: Option<&str>,
    mut run: impl FnMut(Option<String>) -> anyhow::Result<String>,
) -> anyhow::Result<(String, String)> {
    let result = run(Some(folder.clone()).filter(|f| !f.is_empty()));
    let address = match result {
        // A missing folder and a missing program both report spawn_failed. The holder's
        // timeout may still create a terminal, so never retry that ambiguous outcome.
        Err(e)
            if follow
                && !folder.is_empty()
                && crate::core::error_kind(&e) == Some("spawn_failed")
                && !format!("{e:#}").contains("the holder did not answer") =>
        {
            folder = if on.is_some() { String::new() } else { home() };
            run(Some(folder.clone()).filter(|f| !f.is_empty()))?
        }
        result => result?,
    };
    Ok((address, folder))
}

#[cfg(test)]
mod tests {
    #[test]
    fn terminal_folders_retry_only_definite_spawn_failures_in_home() {
        let failed = |message| {
            anyhow::Error::new(crate::core::RpcError(
                serde_json::json!({"message": message, "data": {"kind": "spawn_failed"}}),
            ))
        };
        let mut folders = Vec::new();
        let result = super::run_following_folder("deleted".into(), true, None, |folder| {
            folders.push(folder.clone());
            if folder.as_deref() == Some("deleted") {
                Err(failed("invalid directory"))
            } else {
                Ok("t2".into())
            }
        })
        .unwrap();
        assert_eq!(folders, vec![Some("deleted".into()), Some(super::home())]);
        assert_eq!(result, ("t2".into(), super::home()));
        let result =
            super::run_following_folder("/remote/deleted".into(), true, Some("remote"), |folder| {
                if folder.is_some() {
                    Err(failed("invalid directory"))
                } else {
                    Ok("remote/t2".into())
                }
            })
            .unwrap();
        assert_eq!(result, ("remote/t2".into(), String::new()));
        for (follow, folder, message) in [
            (false, "explicit", "invalid directory"),
            (true, "", "invalid directory"),
            (true, "inherited", "the holder did not answer"),
        ] {
            let mut calls = 0;
            assert!(
                super::run_following_folder(folder.into(), follow, None, |_| {
                    calls += 1;
                    Err(failed(message))
                })
                .is_err()
            );
            assert_eq!(calls, 1);
        }
        let mut calls = 0;
        assert!(
            super::run_following_folder("inherited".into(), true, None, |_| {
                calls += 1;
                Err(anyhow::anyhow!("lost the core"))
            })
            .is_err()
        );
        assert_eq!(calls, 1);
        let mut calls = 0;
        let result = super::run_following_folder("existing".into(), true, None, |_| {
            calls += 1;
            Ok("t1".into())
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(result, ("t1".into(), "existing".into()));
        let mut calls = 0;
        let error = super::run_following_folder("deleted".into(), true, None, |_| {
            calls += 1;
            Err(failed(if calls == 1 { "first" } else { "second" }))
        })
        .unwrap_err();
        assert_eq!(calls, 2);
        assert!(error.to_string().contains("second"));
    }

    #[test]
    fn agent_commands_keep_arguments_out_of_shell_source() {
        let cmd = vec![
            "agent".to_owned(),
            "a 'quoted' task; $(not-a-command)\nnext line".to_owned(),
            "".to_owned(),
        ];
        for login in [false, true] {
            for sh in ["/bin/bash", "/bin/zsh", "/bin/sh", "/bin/dash", "/bin/fish"] {
                let run = super::unix_agent_argv(sh.into(), cmd.clone(), login);
                assert_eq!(run[0], sh);
                assert_eq!(run[1], if login { "-lic" } else { "-ic" });
                assert_eq!(run[3], sh);
                assert_eq!(run[4..], cmd);
                let expected = match (sh.ends_with("/fish"), login) {
                    (true, true) => "command $argv[2..]; exec $argv[1] -li",
                    (true, false) => "command $argv[2..]; exec $argv[1] -i",
                    (false, true) => "\"$@\"; exec \"$0\" -li",
                    (false, false) => "\"$@\"; exec \"$0\" -i",
                };
                assert_eq!(run[2], expected);
                // Whatever the wrapper, a pane shows the agent it runs, not the shell.
                let agent = super::unix_agent_argv(sh.into(), vec!["cursor-agent".into()], login);
                assert_eq!(
                    crate::workspace::programs::of(None, &agent)["key"],
                    "cursor",
                    "{agent:?}"
                );
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn other_shells_run_the_command_on_the_app_path_then_return_to_the_shell() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = crate::test_home();
        let dir = scratch.path();
        // Stands in for nushell: it would fail on sh syntax, so it only records how it was started.
        let nu = dir.join("nu");
        std::fs::write(&nu, "#!/bin/sh\nprintf 'shell:%s\\n' \"$@\"\n").unwrap();
        std::fs::set_permissions(&nu, std::fs::Permissions::from_mode(0o755)).unwrap();
        let task = "a 'quoted' task; $(not-a-command)\nnext line";
        // `env` is found only on this PATH, not on the PATH the terminal starts with.
        let cmd = vec![
            "env".to_owned(),
            "printf".to_owned(),
            "[%s]\n".to_owned(),
            task.to_owned(),
            "".to_owned(),
        ];
        for login in [false, true] {
            let run = super::unix_agent_argv(nu.to_string_lossy().into(), cmd.clone(), login);
            let out = std::process::Command::new(&run[0])
                .args(&run[1..])
                .env("PATH", "/nonexistent")
                .output()
                .unwrap();
            assert_eq!(
                String::from_utf8(out.stdout).unwrap(),
                format!("[{task}]\n[]\nshell:-i\n")
            );
        }
    }
}
