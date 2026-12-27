//! Run saved local session layouts through the same asynchronous path as ordinary
//! launches. The next pane needs the preceding pane's committed ID and geometry.
use super::{LaunchTarget, Program, TabSpec, TerminalLaunch, placement::Placed, run::Checks};
use crate::layout::Axis;
use crate::window::AppWindow;
use gpui::Window;
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::collections::VecDeque;

#[derive(serde::Deserialize)]
struct StartupTab {
    #[serde(default)]
    name: String,
    panes: VecDeque<Vec<String>>,
    split: Option<String>,
}

pub(super) struct LaunchSequence {
    project: Option<String>,
    plan: Plan,
    progress: Option<Progress>,
}

struct Progress {
    first: Value,
    position: (usize, usize),
}

// A reopen must never go through the saved Space's executable startup plan.
enum Plan {
    Project {
        folder: String,
        tabs: VecDeque<StartupTab>,
    },
    Reopen(super::reopen::Plan),
}

/// Only probe on a failed local launch, off the window thread. Never substitute
/// another folder: a saved command must run in the directory the user chose.
pub(super) fn folder_error(folder: &str) -> Option<String> {
    let reason = match std::fs::metadata(folder) {
        Ok(info) if info.is_dir() => return None,
        Ok(_) => "Not a directory",
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "Folder not found",
        Err(_) => "Cannot access folder",
    };
    Some(format!(
        "{reason}: {folder}. Edit the Space to use an existing folder."
    ))
}

fn parse_tabs(value: &Value) -> Result<VecDeque<StartupTab>, String> {
    let tabs: VecDeque<StartupTab> =
        serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
    if tabs.is_empty()
        || tabs.iter().any(|t| {
            t.panes.is_empty()
                || !matches!(t.split.as_deref(), None | Some("right" | "down"))
                || t.panes.iter().any(|argv| {
                    argv.first().is_some_and(|p| p.trim().is_empty())
                        || argv.iter().any(|a| a.contains('\0'))
                })
        })
    {
        return Err("invalid project tabs".into());
    }
    Ok(tabs)
}

impl LaunchSequence {
    pub fn reopen(plan: super::reopen::Plan, project: Option<String>) -> Self {
        Self {
            project,
            progress: None,
            plan: Plan::Reopen(plan),
        }
    }

    pub fn restore_session(&self, space: &mut crate::model::Space) {
        if let Plan::Reopen(plan) = &self.plan {
            space.folder.clone_from(&plan.root);
        }
        if let Some(path) = &self.project {
            space
                .rest
                .insert("nix_project".into(), Value::String(path.clone()));
        }
    }

    pub fn checks(&mut self) -> Checks {
        match &mut self.plan {
            Plan::Project { .. } => Checks::Project,
            Plan::Reopen(plan) => Checks::Reopen {
                check: plan.check(),
                saved: self.project.is_some(),
            },
        }
    }

    pub fn position(&self) -> Option<(usize, usize)> {
        self.progress.as_ref().map(|progress| progress.position)
    }

    pub fn prepare(args: &Value, launch: &mut TerminalLaunch) -> Result<Option<Self>, String> {
        if args.get("project").is_none() && args.get("tabs").is_none() {
            return Ok(None);
        }
        if launch.destination.machine.is_some() {
            return Err("saved projects are local".into());
        }
        let path = AppWindow::string_arg(args, "project")
            .filter(|p| !p.is_empty())
            .ok_or("missing project")?;
        let folder = AppWindow::string_arg(args, "folder")
            .filter(|p| !p.is_empty())
            .ok_or("missing folder")?;
        let mut tabs = args
            .get("tabs")
            .map(parse_tabs)
            .transpose()?
            .unwrap_or_default();
        if let Some(first) = tabs.front_mut() {
            let LaunchTarget::Space { tab_name, .. } = &mut launch.destination.target else {
                unreachable!()
            };
            *tab_name = first.name.trim().to_owned();
            launch.program = Program::direct(first.panes.pop_front());
        }
        Ok(Some(Self {
            project: Some(path),
            plan: Plan::Project { folder, tabs },
            progress: None,
        }))
    }

    pub fn advance(
        &mut self,
        app: &mut AppWindow,
        placed: Placed,
        window: &Window,
    ) -> Result<(Value, Option<TerminalLaunch>), String> {
        let progress = self.progress.get_or_insert(Progress {
            first: placed.reply,
            position: (1, 1),
        });
        let next = self.plan.next(
            app,
            &placed.space,
            placed.pane,
            window,
            &mut progress.position,
        )?;
        Ok((progress.first.clone(), next))
    }
}

impl Plan {
    fn next(
        &mut self,
        app: &mut AppWindow,
        space: &str,
        pane: String,
        window: &Window,
        position: &mut (usize, usize),
    ) -> Result<Option<TerminalLaunch>, String> {
        let (folder, tabs) = match self {
            Plan::Project { folder, tabs } => (folder, tabs),
            Plan::Reopen(plan) => return plan.next(app, space, pane, window, position),
        };
        let Some(current) = tabs.front_mut() else {
            return Ok(None);
        };
        if let Some(argv) = current.panes.pop_front() {
            position.1 += 1;
            let axis = if current.split.as_deref() == Some("down") {
                Axis::Column
            } else {
                Axis::Row
            };
            let mut split = app.prepare_split(
                Some(pane),
                axis,
                Program::Direct(argv),
                Some(folder.clone()),
                window,
            )?;
            split.destination.focus = false;
            return Ok(Some(split));
        }
        tabs.pop_front();
        let Some(tab) = tabs.front_mut() else {
            return Ok(None);
        };
        *position = (position.0 + 1, 1);
        let mut launch = app.prepare_tab(
            Some(space.to_owned()),
            TabSpec {
                name: &tab.name,
                folder: Some(folder.clone()),
                ..Default::default()
            },
            window,
        )?;
        launch.program = Program::direct(tab.panes.pop_front());
        Ok(Some(launch))
    }
}

#[test]
fn a_missing_folder_is_not_a_missing_shell() {
    let dir = std::env::temp_dir();
    assert_eq!(folder_error(dir.to_str().unwrap()), None);
    let missing = dir.join(format!("herdr-missing-{}", std::process::id()));
    let path = missing.to_str().unwrap();
    let message = folder_error(path).unwrap();
    assert!(message.contains("Folder not found") && message.contains(path));
    assert!(folder_error(file!()).unwrap().contains("Not a directory"));
}

#[test]
fn validate_all_project_panes_before_starting_any() {
    let tabs =
        parse_tabs(&json!([{"panes":[[],["echo", "a b", "$HOME"]],"split":"down"}])).unwrap();
    assert!(tabs[0].panes[0].is_empty());
    assert_eq!(tabs[0].panes[1], ["echo", "a b", "$HOME"]);
    for invalid in [
        json!([]),
        json!([{"panes":[]}]),
        json!([{"panes":[[]],"split":"up"}]),
        json!([{"panes":[[]]}, {"panes":[[" "]]}]),
    ] {
        assert!(parse_tabs(&invalid).is_err());
    }
}
