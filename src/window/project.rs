//! Run saved local session layouts through the same asynchronous path as ordinary
//! launches. The next pane needs the preceding pane's committed ID and geometry.
use super::{AppWindow, Axis, LaunchTarget, TerminalLaunch, Value, VecDeque, Window};
#[cfg(test)]
use serde_json::json;

#[derive(serde::Deserialize)]
struct StartupTab {
    #[serde(default)]
    name: String,
    panes: VecDeque<Vec<String>>,
    split: Option<String>,
}

pub(super) struct ProjectStartup {
    pub path: String,
    pub reply: Option<Value>,
    folder: String,
    tabs: VecDeque<StartupTab>,
    pub position: (usize, usize),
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

impl ProjectStartup {
    pub fn prepare(args: &Value, launch: &mut TerminalLaunch) -> Result<Option<Self>, String> {
        if args.get("project").is_none() && args.get("tabs").is_none() {
            return Ok(None);
        }
        if launch.machine.is_some() {
            return Err("saved projects are local".into());
        }
        let path = AppWindow::owned(args, "project")
            .filter(|p| !p.is_empty())
            .ok_or("missing project")?;
        let folder = AppWindow::owned(args, "folder")
            .filter(|p| !p.is_empty())
            .ok_or("missing folder")?;
        let mut tabs = args
            .get("tabs")
            .map(parse_tabs)
            .transpose()?
            .unwrap_or_default();
        if let Some(first) = tabs.front_mut() {
            let LaunchTarget::Space { tab_name, .. } = &mut launch.target else {
                unreachable!()
            };
            *tab_name = first.name.trim().to_owned();
            // Literal argv, not the interactive shell wrapper for space.new --argv.
            launch.argv = first.panes.pop_front();
        }
        Ok(Some(Self {
            path,
            folder,
            tabs,
            reply: None,
            position: (1, 1),
        }))
    }

    pub fn next(
        &mut self,
        app: &mut AppWindow,
        space: &str,
        pane: String,
        window: &Window,
    ) -> Result<Option<TerminalLaunch>, String> {
        let Some(current) = self.tabs.front_mut() else {
            return Ok(None);
        };
        if let Some(argv) = current.panes.pop_front() {
            self.position.1 += 1;
            let axis = if current.split.as_deref() == Some("down") {
                Axis::Column
            } else {
                Axis::Row
            };
            let mut split = app.prepare_split(
                Some(pane),
                axis,
                Some(argv),
                Some(self.folder.clone()),
                window,
            )?;
            split.focus = false;
            return Ok(Some(split));
        }
        self.tabs.pop_front();
        let Some(tab) = self.tabs.front_mut() else {
            return Ok(None);
        };
        self.position = (self.position.0 + 1, 1);
        let mut launch = app.prepare_tab(
            Some(space.to_owned()),
            &tab.name,
            Some(self.folder.clone()),
            None,
            None,
            false,
            window,
        )?;
        launch.argv = tab.panes.pop_front();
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
