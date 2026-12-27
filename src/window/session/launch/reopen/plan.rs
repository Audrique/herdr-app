//! Recheck the original terminals once, and the captured directories at each launch.
use super::super::{LaunchSequence, Program, TabSpec, TerminalLaunch};
use super::{Captured, STALE, Step, Target, capture::FolderCheck};
use crate::{core::Core, window::AppWindow};
use gpui::Window;
use serde_json::json;
use std::collections::VecDeque;

impl Captured {
    pub(super) fn into_sequence(self) -> LaunchSequence {
        let ended = self.steps().map(|step| step.address.clone()).collect();
        let plan = Plan {
            root: self.session.root,
            ended,
            remaining: self.remaining,
            panes: Vec::new(),
            folders: self.folders,
        };
        LaunchSequence::reopen(plan, self.session.project)
    }
}

pub(in super::super) struct Check {
    folders: FolderCheck,
    ended: Vec<String>,
}

impl Check {
    pub fn verify(&self, core: &Core) -> Result<(), String> {
        // The live list often lags a successful kill. Ask Core instead of
        // treating either a stale listing or a disconnected viewer as proof.
        for address in &self.ended {
            let gone = match core.call("terminal.get", json!({"terminal":address})) {
                Ok(record) => record["state"] == "finished",
                Err(e) => crate::core::error_kind(&e) == Some("not_found"),
            };
            if !gone {
                return Err(
                    "Could not verify the terminal ended. Check the original before reopening."
                        .into(),
                );
            }
        }
        if !self.folders.valid() {
            return Err(
                "A closed folder is missing or changed. Open the intended folder manually.".into(),
            );
        }
        Ok(())
    }
}

pub(in super::super) struct Plan {
    pub root: String,
    ended: Vec<String>,
    remaining: VecDeque<Step>,
    panes: Vec<String>,
    folders: FolderCheck,
}

impl Plan {
    pub fn check(&mut self) -> Check {
        Check {
            folders: self.folders.clone(),
            ended: std::mem::take(&mut self.ended),
        }
    }

    pub fn next(
        &mut self,
        app: &mut AppWindow,
        space: &str,
        pane: String,
        window: &Window,
        position: &mut (usize, usize),
    ) -> Result<Option<TerminalLaunch>, String> {
        let Some(step) = self.remaining.pop_front() else {
            return Ok(None);
        };
        let tab = app.model.tab_of(&pane).ok_or(STALE)?;
        self.panes.push(pane);
        let mut launch = match step.target {
            Target::Tab(name) => {
                *position = (position.0 + 1, 1);
                app.prepare_tab(
                    Some(space.into()),
                    TabSpec {
                        name: &name,
                        folder: Some(step.folder),
                        ..Default::default()
                    },
                    window,
                )?
            }
            Target::Split { after, axis } => {
                position.1 += 1;
                let anchor = self.panes.get(after).ok_or(STALE)?;
                if tab.root.find(anchor).is_none()
                    || app
                        .model
                        .space_of(anchor)
                        .is_none_or(|s| s.id != space || s.machine.is_some())
                {
                    return Err(STALE.into());
                }
                app.prepare_split(
                    Some(anchor.clone()),
                    axis,
                    Program::direct(None),
                    Some(step.folder),
                    window,
                )?
            }
            Target::Neighbor { .. } => return Err(STALE.into()),
        };
        if launch.destination.machine.is_some() {
            return Err(STALE.into());
        }
        launch.destination.focus = false;
        Ok(Some(launch))
    }
}
