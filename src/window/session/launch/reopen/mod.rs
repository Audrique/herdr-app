//! Recently Closed is local and volatile. Capture intent before removing a layout,
//! publish only after Core accepts the kills. No inference from vanished panes,
//! no executable history, and no restoring a model containing dead addresses.
mod capture;
mod plan;

pub(in crate::window) use capture::Draft;
pub(super) use plan::{Check, Plan};

use super::{Program, TabSpec};
use crate::{layout::Axis, window::AppWindow};
use gpui::{Context, Window};
use serde_json::{Value, json};
use std::collections::{BTreeSet, VecDeque};

const STALE: &str = "This closed item is no longer available.";
const LIMIT: usize = 20;

#[derive(Default)]
pub(in crate::window) struct Closed {
    next_id: u64,
    entries: VecDeque<(u64, Captured)>,
}

impl Closed {
    pub fn reset(&mut self) {
        // A confirmation opened before reconnect must never refer to a new row.
        self.entries.clear();
    }

    pub fn remember(&mut self, entry: Captured) {
        self.next_id += 1;
        self.entries.push_front((self.next_id, entry));
        self.entries.truncate(LIMIT);
    }

    pub fn rows(&self) -> Vec<Value> {
        self.entries
            .iter()
            .map(|(id, e)| {
                json!({
                    "id": id, "label": e.session.label, "folder": e.first.folder, "count": e.count()
                })
            })
            .collect()
    }
}

// Only labels assigned to a tab/session, local folders and split instructions.
// A closed pane splits a surviving neighbor. No sibling is ever relaunched.
enum Target {
    Tab(String),
    Neighbor {
        tab: String,
        pane: String,
        axis: Axis,
    },
    Split {
        after: usize,
        axis: Axis,
    },
}

struct Step {
    target: Target,
    address: String,
    folder: String,
}

struct Session {
    label: String,
    space: Option<String>,
    name: String,
    root: String,
    project: Option<String>,
}

pub(in crate::window) struct Captured {
    session: Session,
    first: Step,
    remaining: VecDeque<Step>,
    folders: capture::FolderCheck,
}

impl Captured {
    fn count(&self) -> usize {
        1 + self.remaining.len()
    }
    fn steps(&self) -> impl Iterator<Item = &Step> {
        std::iter::once(&self.first).chain(&self.remaining)
    }
}

fn picker(agent: &Value, count: usize) -> Result<Option<Vec<String>>, String> {
    match (agent, count) {
        (Value::Null, _) => Ok(None),
        (Value::String(a), 1) if a == "pi" => Ok(Some(vec!["pi".into(), "--resume".into()])),
        (Value::String(a), 1) if a == "codex" => Ok(Some(vec![
            "codex".into(),
            "--no-daemon".into(),
            "resume".into(),
        ])),
        _ => Err("Choose Pi or Codex for a single closed terminal.".into()),
    }
}

impl AppWindow {
    pub(in crate::window) fn closed_action(
        &mut self,
        name: &str,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let id = args["entry"].as_u64().ok_or(STALE)?;
        let index = self
            .closed
            .entries
            .iter()
            .position(|(key, _)| *key == id)
            .ok_or(STALE)?;
        if name == "app.forget_closed" {
            self.closed.entries.remove(index);
            return Ok(());
        }
        self.require_document(None)?;
        let entry = &self.closed.entries[index].1;
        if entry
            .steps()
            .any(|s| self.model.pane_of(&s.address).is_some())
        {
            return Err(
                "The terminal is still present. Check the original before reopening.".into(),
            );
        }
        let agent = &args["agent"];
        let argv = picker(agent, entry.count())?;
        let scope = json!([id, agent]);
        let first = &entry.first;
        if args["confirmed"] != scope {
            let action = match &argv {
                Some(words) => format!("{} · choose a saved conversation", words.join(" ")),
                None => format!("Fresh shells: {} · no commands replayed", entry.count()),
            };
            let folders = entry
                .steps()
                .map(|s| s.folder.as_str())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
                .join("\n");
            let detail = format!(
                "{}\n{action}\n{folders}\nNormal shell and tool startup applies.",
                entry.session.label
            );
            self.confirm(
                "Reopen?",
                &detail,
                "app.reopen",
                json!({"entry":id,"agent":agent,"confirmed":scope}),
                window,
                cx,
            );
            return Ok(());
        }
        // Never follow focus. If the original session is gone create a new
        // local one, not a tab in some other project with the same name.
        let space = entry
            .session
            .space
            .as_deref()
            .and_then(|id| self.model.space(id));
        if space.is_some_and(|s| s.machine.is_some() || s.folder != entry.session.root) {
            return Err(STALE.into());
        }
        let folder = Some(first.folder.clone());
        let session_name = entry.session.name.clone();
        let tab_name = match &first.target {
            Target::Tab(name) => name.clone(),
            _ => String::new(),
        };
        let spec = TabSpec {
            name: &tab_name,
            folder,
            argv,
            task: None,
            focus: true,
        };
        let launch = match (space, &first.target) {
            (Some(s), Target::Neighbor { tab, pane, axis })
                if s.tab(tab).is_some_and(|t| t.root.find(pane).is_some()) =>
            {
                self.prepare_split(
                    Some(pane.clone()),
                    *axis,
                    Program::agent(spec.argv, None, false),
                    spec.folder,
                    window,
                )?
            }
            (Some(s), _) => self.prepare_tab(Some(s.id.clone()), spec, window)?,
            (None, _) => self.prepare_space(&session_name, None, spec, window),
        };
        if launch.destination.machine.is_some() {
            return Err(STALE.into());
        }
        // One shot: once a launch has been submitted, even an ambiguous error
        // or a partial multi-pane start must not replay it on a second click.
        let (_, entry) = self.closed.entries.remove(index).ok_or(STALE)?;
        let sequence = entry.into_sequence();
        self.start_launch(
            super::Prepared {
                launch,
                sequence: Some(sequence),
            },
            name,
            None,
            window,
            cx,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_interactive_pickers_for_single_terminals() {
        assert_eq!(picker(&Value::Null, 3).unwrap(), None);
        assert_eq!(
            picker(&json!("pi"), 1).unwrap().unwrap(),
            ["pi", "--resume"]
        );
        assert_eq!(
            picker(&json!("codex"), 1).unwrap().unwrap(),
            ["codex", "--no-daemon", "resume"]
        );
        assert!(picker(&json!("codex"), 2).is_err());
        assert!(picker(&json!("pi --continue"), 1).is_err());
        assert!(picker(&json!(["sh", "-c"]), 1).is_err());
    }
}
