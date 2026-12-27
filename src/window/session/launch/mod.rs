//! Plan against the current window, run on the originating Core, then validate
//! the destination again before placing a terminal or advancing a saved session.

mod placement;
mod prepare;
mod program;
mod project;
pub(in crate::window) mod reopen;
mod run;

use crate::window::AppWindow;
use crate::{layout::Axis, mods};
use gpui::{Context, Window};
use program::Program;
use project::LaunchSequence;
use run::{Checks, StartedTerminal};
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Default)]
struct TabSpec<'a> {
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

struct Destination {
    target: LaunchTarget,
    machine: Option<String>,
    space: String,
    tab: String,
    pane: String,
    focus: bool,
    size: Option<(u16, u16)>,
}

struct TerminalLaunch {
    destination: Destination,
    program: Program,
    cwd: String,
    follow: bool,
}

pub(in crate::window) struct Prepared {
    launch: TerminalLaunch,
    sequence: Option<LaunchSequence>,
}

#[cfg(test)]
impl Prepared {
    pub(in crate::window) fn set_initial_size(&mut self, size: (u16, u16)) -> String {
        self.launch.destination.size = Some(size);
        self.launch.destination.pane.clone()
    }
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

    fn begin(&mut self, launch: &Destination, view: LaunchView) -> u64 {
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

impl PendingLaunch {
    fn failure(&self, error: String) -> (&str, String) {
        // Retrying the whole plan after the first commit may run commands twice.
        let Some((tab, pane)) = self.sequence.as_ref().and_then(LaunchSequence::position) else {
            return (&self.name, error);
        };
        (
            "Session setup",
            format!(
                "Session started, but tab {tab}, pane {pane} failed. Earlier panes were left running. {error}"
            ),
        )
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
        prepared: Prepared,
        name: &str,
        reply: Option<std::sync::mpsc::Sender<Value>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Prepared {
            launch,
            mut sequence,
        } = prepared;
        let destination = &launch.destination;
        let revision = self.launches.begin(destination, self.launch_view());
        let generation = self.core_generation;
        let core = self.core.clone();
        let display = crate::terminal::initial_display(window);
        let name = name.to_owned();
        let checks = sequence
            .as_mut()
            .map_or(Checks::Ordinary, LaunchSequence::checks);
        // A native New session or Reopen can land outside the selected Space.
        // Retire its header only on a successful, still-focused launch.
        let reopening = matches!(checks, Checks::Reopen { .. }) && destination.focus;
        let previous_header = (destination.focus
            && (reopening
                || (!checks.saved_session()
                    && matches!(destination.target, LaunchTarget::Space { .. })))
            && self.host.keyboard.managed())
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
        let job = cx
            .background_executor()
            .spawn(async move { launch.run(core, display, checks) });
        cx.spawn_in(window, async move |this, cx| {
            let (destination, started) = job.await;
            let response = this
                .update_in(cx, |this, window, cx| {
                    this.launches.pending.remove(&destination.pane);
                    started
                        .as_ref()
                        .map_err(Clone::clone)
                        .and_then(|terminal| {
                            this.finish_launch(destination, terminal, &mut pending, window, cx)
                        })
                        .map_err(|error| {
                            let (title, message) = pending.failure(error);
                            tracing::warn!("{} failed: {message}", pending.name);
                            if pending.reply.is_none() && !this.draining {
                                this.command_error(title, &message, window, cx);
                            }
                            message
                        })
                })
                .unwrap_or_else(|_| {
                    if let Ok(terminal) = started {
                        terminal.discard(cx.background_executor());
                    }
                    Err("the window closed during launch".into())
                });
            if let Some(reply) = pending.reply {
                let _ = reply.send(response.unwrap_or_else(|error| json!({"error":error})));
            }
        })
        .detach();
    }

    fn finish_launch(
        &mut self,
        destination: Destination,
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
        let new_space = matches!(destination.target, LaunchTarget::Space { .. });
        // Snapshot at commit so undo preserves edits made during the Core call.
        let before = if new_space || pending.sequence.is_some() {
            None
        } else {
            let target = match &destination.target {
                LaunchTarget::Split { target, .. } => Some(target.clone()),
                _ => None,
            };
            self.model
                .space(&destination.space)
                .cloned()
                .map(|old| (old, target))
        };
        let address = &started.address;
        let placed = self
            .commit_launch(destination, started, same_view)
            .inspect_err(|_| {
                if self.model.pane_of(address).is_none() {
                    self.kill_terminals(vec![address.clone()], None, cx);
                }
            })?;
        let space = &placed.space;
        // A reopened split can belong to a different tab than the active one.
        if pending.reopening && same_view {
            self.model.focus_pane(&placed.pane);
        }
        if pending.previous_header.is_some()
            && same_view
            && self.model.active.as_ref() == Some(space)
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

        if new_space && let Some(sequence) = &pending.sequence {
            sequence.restore_session(self.model.space_mut(space).expect("just created"));
        }
        self.sync_with_launch(Some(placed.fresh(address)), window, cx);
        self.flush_documents(false, window, cx);
        let Some(sequence) = &mut pending.sequence else {
            return Ok(placed.reply);
        };
        let (reply, next) = sequence.advance(self, placed, window)?;
        if let Some(launch) = next {
            self.start_launch(
                Prepared {
                    launch,
                    sequence: pending.sequence.take(),
                },
                &pending.name,
                pending.reply.take(),
                window,
                cx,
            );
        }
        Ok(reply)
    }
}
