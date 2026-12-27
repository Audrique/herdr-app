//! Recently Closed is local and volatile. Capture intent before removing a layout,
//! publish only after Core accepts the kills. No inference from vanished panes,
//! no executable history, and no restoring a model containing dead addresses.
use super::{LaunchSequence, Program, TabSpec, TerminalLaunch};
use crate::window::{AppWindow, home};
use crate::{
    core::Core,
    layout::{Axis, Node},
    model::{self, Model},
};
use gpui::{Context, Window};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

const STALE: &str = "This closed item is no longer available.";
const LIMIT: usize = 20;
const MAX_PANES: usize = 32;

#[derive(Default)]
pub(in crate::window) struct Closed {
    next_id: u64,
    entries: VecDeque<(u64, Entry)>,
}

impl Closed {
    pub fn reset(&mut self) {
        // A confirmation opened before reconnect must never refer to a new row.
        self.entries.clear();
    }

    pub fn remember(&mut self, entry: Entry) {
        self.next_id += 1;
        self.entries.push_front((self.next_id, entry));
        self.entries.truncate(LIMIT);
    }

    pub fn rows(&self) -> Vec<Value> {
        self.entries
            .iter()
            .map(|(id, e)| {
                json!({
                    "id": id, "label": e.label, "folder": e.steps[0].folder, "count": e.steps.len()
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

pub(in crate::window) struct Entry {
    label: String,
    space: Option<String>,
    name: String,
    root: String,
    project: Option<String>,
    steps: VecDeque<Step>,
    folders: FolderCheck,
}

// Compare the actual directory, not just the spelling of a worktree path.
// Do both filesystem passes off the window thread.
#[derive(PartialEq)]
struct Directory {
    canonical: PathBuf,
    created: Option<SystemTime>,
    #[cfg(unix)]
    inode: (u64, u64),
}

fn directory(path: &str) -> Option<Directory> {
    let path = Path::new(path);
    if !path.is_absolute() {
        return None;
    }
    let canonical = path.canonicalize().ok()?;
    let meta = canonical.metadata().ok()?;
    if !meta.is_dir() {
        return None;
    }
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    Some(Directory {
        canonical,
        created: meta.created().ok(),
        #[cfg(unix)]
        inode: (meta.dev(), meta.ino()),
    })
}

#[derive(Clone, Default)]
struct FolderCheck(Arc<BTreeMap<String, Directory>>);

impl FolderCheck {
    pub fn valid(&self) -> bool {
        !self.0.is_empty()
            && self
                .0
                .iter()
                .all(|(path, original)| directory(path).as_ref() == Some(original))
    }
}

impl Entry {
    fn new(label: String, space: Option<&model::Space>) -> Self {
        Self {
            label,
            space: space.map(|s| s.id.clone()),
            name: space.map(|s| s.name.clone()).unwrap_or_default(),
            root: space.map(|s| s.folder.clone()).unwrap_or_default(),
            project: space
                .and_then(|s| s.rest.get("nix_project")?.as_str())
                .map(str::to_owned),
            steps: VecDeque::new(),
            folders: FolderCheck::default(),
        }
    }

    pub fn snapshot(mut self) -> Option<Self> {
        let mut folders = BTreeMap::new();
        for path in self
            .steps
            .iter()
            .map(|s| &s.folder)
            .chain([&self.root])
            .chain(&self.project)
        {
            if !folders.contains_key(path) {
                folders.insert(path.clone(), directory(path)?);
            }
        }
        self.folders = FolderCheck(Arc::new(folders));
        Some(self)
    }

    fn terminal(&mut self, address: &str, target: Target, cwd: Option<&String>) -> Option<()> {
        let folder = cwd.unwrap_or(&self.root);
        if address.contains('/')
            || !Path::new(folder).is_absolute()
            || folder.chars().any(char::is_control)
            || self.steps.len() >= MAX_PANES
        {
            return None;
        }
        self.steps.push_back(Step {
            target,
            address: address.to_owned(),
            folder: folder.clone(),
        });
        Some(())
    }

    // Split inserts immediately after its target. Build siblings right-to-left
    // before subdividing the first child, so e.g. (A over B) | C stays nested.
    fn layout(
        &mut self,
        node: &Node,
        target: Target,
        cwds: &HashMap<String, String>,
    ) -> Option<()> {
        let mut first = node;
        let mut siblings = Vec::new();
        while first.terminal().is_none() {
            let axis = first.axis()?;
            let (child, tail) = first.children().split_first()?;
            siblings.extend(tail.iter().rev().map(|n| (n, axis)));
            first = child;
        }
        let after = self.steps.len();
        let address = first.terminal()?;
        self.terminal(address, target, cwds.get(address))?;
        for (child, axis) in siblings {
            self.layout(child, Target::Split { after, axis }, cwds)?;
        }
        Some(())
    }
}

pub(in crate::window) struct Check {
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

pub(in crate::window) struct Plan {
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
        if launch.machine.is_some() {
            return Err(STALE.into());
        }
        launch.focus = false;
        Ok(Some(launch))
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
    pub(in crate::window) fn closed_layout(
        &self,
        person: bool,
        args: &Value,
        command: &str,
        id: &str,
    ) -> Option<Entry> {
        // Only a scoped review, not CLI cleanup or Remove worktree's confirmed:true.
        if !person || !args["confirmed"].is_array() || crate::platform::wsl::active().is_some() {
            return None;
        }
        let space = self.model.space(id).or_else(|| self.model.space_of(id))?;
        if space.machine.is_some() {
            return None;
        }
        let name = self.model.space_name(space, &home());
        let mut entry = Entry::new(format!("Session · {name}"), Some(space));
        match command {
            "space.close" => {
                entry.space = None;
                for tab in &space.tabs {
                    entry.layout(
                        &tab.root,
                        Target::Tab(tab.name.clone()),
                        &self.directories.cwds,
                    )?;
                }
            }
            "tab.close" => {
                let tab = space.tab(id)?;
                entry.label = format!("Tab · {name} · {}", Model::tab_name(space, tab));
                entry.layout(
                    &tab.root,
                    Target::Tab(tab.name.clone()),
                    &self.directories.cwds,
                )?;
            }
            "pane.close" => {
                let tab = self.model.tab_of(id)?;
                let parent = tab.root.parent_of(id)?;
                let pane = parent.children().iter().position(|n| n.id == id)?;
                let neighbor = parent
                    .children()
                    .get(if pane == 0 { 1 } else { pane - 1 })?
                    .panes()
                    .first()?
                    .id
                    .clone();
                entry.label = format!("Pane · {name} · {}", Model::tab_name(space, tab));
                entry.layout(
                    tab.root.find(id)?,
                    Target::Neighbor {
                        tab: tab.id.clone(),
                        pane: neighbor,
                        axis: parent.axis()?,
                    },
                    &self.directories.cwds,
                )?;
            }
            _ => return None,
        }
        (!entry.steps.is_empty()).then_some(entry)
    }

    pub(in crate::window) fn closed_agent(&self, address: &str) -> Option<Entry> {
        if crate::platform::wsl::active().is_some() {
            return None;
        }
        let pane = self.model.pane_of(address);
        let space = pane.as_deref().and_then(|p| self.model.space_of(p));
        if space.is_some_and(|s| s.machine.is_some()) {
            return None;
        }
        let mut label = format!("Agent · {address}");
        if let Some(name) = self.inventory.live.get(address)?["labels"][Self::AGENT_NAME_LABEL]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            label.push_str(&format!(" · {name}"));
        }
        let mut entry = Entry::new(label, space);
        entry.terminal(
            address,
            Target::Tab(String::new()),
            self.directories.cwds.get(address),
        )?;
        if space.is_none() {
            entry.root = entry.steps[0].folder.clone();
        }
        Some(entry)
    }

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
            .steps
            .iter()
            .any(|s| self.model.pane_of(&s.address).is_some())
        {
            return Err(
                "The terminal is still present. Check the original before reopening.".into(),
            );
        }
        let agent = &args["agent"];
        let argv = picker(agent, entry.steps.len())?;
        let scope = json!([id, agent]);
        let first = &entry.steps[0];
        if args["confirmed"] != scope {
            let action = match &argv {
                Some(words) => format!("{} · choose a saved conversation", words.join(" ")),
                None => format!("Fresh shells: {} · no commands replayed", entry.steps.len()),
            };
            let folders = entry
                .steps
                .iter()
                .map(|s| s.folder.as_str())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
                .join("\n");
            let detail = format!(
                "{}\n{action}\n{folders}\nNormal shell and tool startup applies.",
                entry.label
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
        let space = entry.space.as_deref().and_then(|id| self.model.space(id));
        if space.is_some_and(|s| s.machine.is_some() || s.folder != entry.root) {
            return Err(STALE.into());
        }
        let folder = Some(first.folder.clone());
        let session_name = entry.name.clone();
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
        if launch.machine.is_some() {
            return Err(STALE.into());
        }
        // One shot: once a launch has been submitted, even an ambiguous error
        // or a partial multi-pane start must not replay it on a second click.
        let (_, mut entry) = self.closed.entries.remove(index).ok_or(STALE)?;
        let ended = entry.steps.iter().map(|s| s.address.clone()).collect();
        entry.steps.pop_front();
        let plan = Plan {
            root: entry.root,
            ended,
            remaining: entry.steps,
            panes: Vec::new(),
            folders: entry.folders,
        };
        let sequence = LaunchSequence::reopen(plan, entry.project);
        self.start_launch(launch, name, None, Some(sequence), window, cx);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{layout::Content, model::Tab};

    fn entry() -> Entry {
        let mut entry = Entry::new("Session".into(), None);
        entry.root = std::env::temp_dir().to_str().unwrap().to_owned();
        entry
    }

    #[test]
    fn split_plan_builds_outer_siblings_before_subdividing_their_anchor() {
        let mut tab = Tab::new("tab", "", "a", "t1");
        assert!(
            tab.root
                .split("a", Axis::Row, model::pane("b", "t2"), "s1".into())
        );
        assert!(
            tab.root
                .split("a", Axis::Column, model::pane("c", "t3"), "s2".into())
        );
        assert!(
            tab.root
                .split("b", Axis::Column, model::pane("d", "t4"), "s3".into())
        );
        let mut e = entry();
        e.layout(&tab.root, Target::Tab("First".into()), &HashMap::new())
            .unwrap();
        let mut restored = Tab::new("new", "First", "0", "t1");
        for (i, step) in e.steps.iter().enumerate().skip(1) {
            let Target::Split { after, axis } = step.target else {
                panic!("expected a split")
            };
            assert!(restored.root.split(
                &after.to_string(),
                axis,
                model::pane(&i.to_string(), &step.address),
                format!("s{i}")
            ));
        }
        assert_eq!(
            model::addresses(&restored.root),
            model::addresses(&tab.root)
        );
        assert_eq!(restored.root.children().len(), 2);
        assert!(
            restored
                .root
                .children()
                .iter()
                .all(|n| n.axis() == Some(Axis::Column))
        );
    }

    #[test]
    fn remote_and_mod_panes_are_never_launch_instructions() {
        let mut e = entry();
        assert!(
            e.terminal("other/t1", Target::Tab(String::new()), None)
                .is_none()
        );
        let node = Node::block(
            "m",
            Content::Mod {
                name: "custom".into(),
                props: json!({"argv":["secret"]}),
            },
        );
        assert!(
            e.layout(&node, Target::Tab(String::new()), &HashMap::new())
                .is_none()
        );
        assert!(e.steps.is_empty());
    }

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

    #[test]
    fn reconnect_and_eviction_cannot_retarget_a_confirmation() {
        let mut closed = Closed::default();
        let make = || {
            let mut e = entry();
            e.terminal("t1", Target::Tab(String::new()), None).unwrap();
            e
        };
        for _ in 0..=LIMIT {
            closed.remember(make());
        }
        assert_eq!(closed.rows().len(), LIMIT);
        assert_eq!(closed.rows().last().unwrap()["id"], 2);
        let last = closed.rows()[0]["id"].clone();
        closed.reset();
        assert!(closed.rows().is_empty());
        closed.remember(make());
        assert_ne!(closed.rows()[0]["id"], last);
    }

    #[test]
    fn replaced_or_missing_directory_is_not_the_original_worktree() {
        let scratch = crate::test_home();
        let root = scratch.path();
        let path = root.join("worktree");
        std::fs::create_dir_all(&path).unwrap();
        let mut e = entry();
        e.root = path.to_str().unwrap().to_owned();
        let check = e.snapshot().unwrap().folders;
        assert!(check.valid());
        std::fs::rename(&path, root.join("old")).unwrap();
        assert!(!check.valid());
        std::fs::create_dir(&path).unwrap();
        #[cfg(unix)]
        assert!(!check.valid());
    }
}
