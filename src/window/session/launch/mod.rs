//! Plan against the current window, run on the originating Core, then validate
//! the destination again before placing a terminal or advancing a saved session.

mod prepare;
mod program;
mod project;
pub(in crate::window) mod reopen;

use crate::window::{AppWindow, home};
use crate::{core::Core, layout::Axis, model::Tab, mods};
use gpui::{Context, Window};
use program::Program;
pub(in crate::window) use project::LaunchSequence;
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

enum LaunchTarget {
    Space { name: String, tab_name: String },
    Tab { name: String },
    Split { target: String, axis: Axis },
}

pub(in crate::window) struct TerminalLaunch {
    target: LaunchTarget,
    pub(in crate::window) machine: Option<String>,
    space: String,
    tab: String,
    pub(in crate::window) pane: String,
    focus: bool,
    program: Program,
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
        check: Option<reopen::Check>,
        saved_session: bool,
    ) -> Result<StartedTerminal, String> {
        if let Some(check) = check {
            check.verify(&core)?;
        }
        let on = self.machine.as_deref();
        let labels = json!({
            "herdr.space": crate::model::local_id(&self.space, on),
            "herdr.tab": crate::model::local_id(&self.tab, on),
            "herdr.seen": "0",
            "herdr.launch": self.pane,
        });
        let (address, cwd) = run_following_folder(self.cwd.clone(), self.follow, on, |cwd| {
            self.program.run(|argv| {
                core.run(
                    argv,
                    cwd.clone(),
                    labels.clone(),
                    on,
                    self.size,
                    display.clone(),
                )
            })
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
    fn split_machine(&self, address: Option<&str>, space: &str) -> Option<String> {
        address
            .and_then(|a| a.split_once('/').map(|(m, _)| m.to_owned()))
            .or_else(|| self.machine_of(space))
    }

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
}
