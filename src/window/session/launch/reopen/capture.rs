//! Capture local layout intent on the UI thread, then identify the actual
//! worktrees off-thread before exit cleanup can replace a directory.
use super::{Captured, Session, Step, Target};
use crate::{
    layout::Node,
    model,
    window::{AppWindow, home},
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

const MAX_PANES: usize = 32;

pub(in crate::window) struct Draft {
    session: Session,
    steps: VecDeque<Step>,
}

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

#[derive(Clone)]
pub(super) struct FolderCheck(Arc<BTreeMap<String, Directory>>);

impl FolderCheck {
    pub(super) fn valid(&self) -> bool {
        self.0
            .iter()
            .all(|(path, original)| directory(path).as_ref() == Some(original))
    }
}

impl Draft {
    fn new(label: String, space: Option<&model::Space>) -> Self {
        Self {
            session: Session {
                label,
                space: space.map(|s| s.id.clone()),
                name: space.map(|s| s.name.clone()).unwrap_or_default(),
                root: space.map(|s| s.folder.clone()).unwrap_or_default(),
                project: space
                    .and_then(|s| s.rest.get("nix_project")?.as_str())
                    .map(str::to_owned),
            },
            steps: VecDeque::new(),
        }
    }

    pub(in crate::window) fn snapshot(mut self) -> Option<Captured> {
        let first = self.steps.pop_front()?;
        let mut folders = BTreeMap::new();
        for path in self
            .steps
            .iter()
            .map(|s| &s.folder)
            .chain([&first.folder, &self.session.root])
            .chain(&self.session.project)
        {
            if !folders.contains_key(path) {
                folders.insert(path.clone(), directory(path)?);
            }
        }
        Some(Captured {
            session: self.session,
            first,
            remaining: self.steps,
            folders: FolderCheck(Arc::new(folders)),
        })
    }

    fn terminal(&mut self, address: &str, target: Target, cwd: Option<&String>) -> Option<()> {
        let folder = cwd.unwrap_or(&self.session.root);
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

impl AppWindow {
    pub(in crate::window) fn closed_layout(
        &self,
        person: bool,
        args: &Value,
        command: &str,
        id: &str,
    ) -> Option<Draft> {
        // Only a scoped review, not CLI cleanup or Remove worktree's confirmed:true.
        if !person || !args["confirmed"].is_array() || crate::platform::wsl::active().is_some() {
            return None;
        }
        let space = self.model.space(id).or_else(|| self.model.space_of(id))?;
        if space.machine.is_some() {
            return None;
        }
        let name = self.model.space_name(space, &home());
        let mut entry = Draft::new(format!("Session · {name}"), Some(space));
        match command {
            "space.close" => {
                entry.session.space = None;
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
                entry.session.label = format!("Tab · {name} · {}", space.tab_name(tab));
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
                entry.session.label = format!("Pane · {name} · {}", space.tab_name(tab));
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

    pub(in crate::window) fn closed_agent(&self, address: &str) -> Option<Draft> {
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
        let mut entry = Draft::new(label, space);
        entry.terminal(
            address,
            Target::Tab(String::new()),
            self.directories.cwds.get(address),
        )?;
        if space.is_none() {
            entry.session.root = entry.steps.front()?.folder.clone();
        }
        Some(entry)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Closed, LIMIT};
    use super::*;
    use crate::{
        layout::{Axis, Content},
        model::Tab,
    };

    use serde_json::json;

    fn entry() -> Draft {
        let mut entry = Draft::new("Session".into(), None);
        entry.session.root = std::env::temp_dir().to_str().unwrap().to_owned();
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
    fn empty_plan_cannot_be_recorded() {
        let scratch = crate::test_home();
        let mut e = entry();
        e.session.root = scratch.path().to_str().unwrap().to_owned();
        assert!(e.snapshot().is_none());
    }

    #[test]
    fn replaced_or_missing_directory_is_not_the_original_worktree() {
        let scratch = crate::test_home();
        let root = scratch.path();
        let path = root.join("worktree");
        std::fs::create_dir_all(&path).unwrap();
        let mut e = entry();
        e.session.root = path.to_str().unwrap().to_owned();
        e.terminal("t1", Target::Tab(String::new()), None).unwrap();
        let check = e.snapshot().unwrap().folders;
        assert!(check.valid());
        std::fs::rename(&path, root.join("old")).unwrap();
        assert!(!check.valid());
        std::fs::create_dir(&path).unwrap();
        #[cfg(unix)]
        assert!(!check.valid());
    }

    #[test]
    fn reconnect_and_eviction_cannot_retarget_a_confirmation() {
        let mut closed = Closed::default();
        let scratch = crate::test_home();
        let make = || {
            let mut e = entry();
            e.session.root = scratch.path().to_str().unwrap().to_owned();
            e.terminal("t1", Target::Tab(String::new()), None).unwrap();
            e.snapshot().unwrap()
        };
        for _ in 0..=LIMIT {
            closed.remember(make());
        }
        assert_eq!(closed.rows().len(), LIMIT);
        assert_eq!(closed.rows()[0]["count"], 1);
        assert_eq!(closed.rows()[0]["folder"], scratch.path().to_str().unwrap());
        assert_eq!(closed.rows().last().unwrap()["id"], 2);
        let last = closed.rows()[0]["id"].clone();
        closed.reset();
        assert!(closed.rows().is_empty());
        closed.remember(make());
        assert_ne!(closed.rows()[0]["id"], last);
    }
}
