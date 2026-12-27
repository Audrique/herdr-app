use crate::model;
use crate::window::{AppWindow, FolderCheck};
use gpui::*;
use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(in crate::window) struct Directories {
    /// Live folders by address (from the shell process).
    pub(in crate::window) cwds: HashMap<String, String>,
    /// When each terminal's repo and branch were last read, and what it was doing.
    pub(in crate::window) checked: HashMap<String, FolderCheck>,
}

/// Changes made outside Herdr (a commit in another app): looked for this often,
/// in repos, while the window is in front.
const FOLDER_FALLBACK: Duration = Duration::from_secs(60);

/// An agent working, or a program other than the shell in front (an agent
/// between turns isn't, even started from a shell).
fn busy(rec: &Value) -> bool {
    let program = |k: &str| rec["program"][k].as_bool() == Some(true);
    rec["status"] == "working" || !(program("shell") || program("agent"))
}

/// Whether to ask a terminal's folder for its repo and branch again: only when
/// the answer could have changed. It moved, a command or an agent's turn just
/// ended there (a checkout, a commit), or a repo's fallback is due.
fn recheck(last: Option<&FolderCheck>, cwd: &str, busy: bool, active: bool) -> bool {
    let Some(last) = last else { return true };
    last.cwd != cwd
        || (last.busy && !busy)
        || (active && last.repo && last.at.elapsed() > FOLDER_FALLBACK)
}

/// The repo a folder is in (a worktree counts as its main checkout's), else the
/// folder itself, and the branch; and whether it is a repo (or git couldn't say).
fn folder_info(cwd: &str, home: &str, on: Option<&str>) -> (model::FolderInfo, bool) {
    let none = model::FolderInfo {
        top: cwd.into(),
        branch: None,
    };
    if on.is_none() && cwd == home {
        return (none, false);
    }
    let args = [
        "-C",
        cwd,
        "rev-parse",
        "--show-toplevel",
        "--abbrev-ref",
        "HEAD",
    ]
    .map(str::to_owned);
    let Ok(result) = crate::core::exec::run("git", &args, None, on, crate::core::exec::EXEC_LIMIT)
    else {
        return (none, true);
    };
    if result.code != 0 {
        // Retry unreadable and empty repositories. Only a definite negative is cacheable.
        let missing = result
            .stderr
            .to_lowercase()
            .contains("not a git repository");
        return (none, !missing);
    }
    let out: Vec<String> = result.stdout.lines().map(str::to_owned).collect();
    let [top, head] = out.as_slice() else {
        return (none, true);
    };
    let branch = (head != "HEAD").then(|| head.clone());
    (
        model::FolderInfo {
            top: top.clone(),
            branch,
        },
        true,
    )
}

impl AppWindow {
    /// Reads each terminal's live folder, and its repo and branch for mods.
    pub(in crate::window) fn track_folders(&mut self, cx: &mut Context<Self>) {
        let home = crate::workspace::home().to_string_lossy().into_owned();
        let mut todo: HashMap<(Option<String>, String), Vec<String>> = HashMap::new();
        let mut moved = false;
        for (addr, rec) in self.inventory.live.iter() {
            // Core's live folder of what runs there (any machine), else the shell's (local).
            let cwd = rec
                .get("foreground")
                .and_then(|f| f.get("cwd"))
                .and_then(Value::as_str)
                .map(str::to_owned)
                // (a pid on another machine or inside WSL means nothing here)
                .or_else(|| {
                    rec.get("pid")
                        .and_then(Value::as_u64)
                        .filter(|_| !addr.contains('/') && crate::platform::wsl::active().is_none())
                        .and_then(crate::platform::process_cwd::read)
                        .map(|p| p.to_string_lossy().into_owned())
                })
                .or_else(|| rec.get("cwd").and_then(Value::as_str).map(str::to_owned));
            let Some(cwd) = cwd else { continue };
            let busy = busy(rec);
            let last = self.directories.checked.get_mut(addr);
            if recheck(last.as_deref(), &cwd, busy, self.window_active) {
                moved |= self.directories.cwds.get(addr) != Some(&cwd);
                self.directories.cwds.insert(addr.clone(), cwd.clone());
                let repo = last.as_ref().is_none_or(|l| l.cwd != cwd || l.repo); // until git says otherwise
                self.directories.checked.insert(
                    addr.clone(),
                    FolderCheck {
                        at: Instant::now(),
                        cwd: cwd.clone(),
                        busy,
                        repo,
                    },
                );
                // Another machine's terminal (`vps/t7`): git runs there.
                todo.entry((addr.split_once('/').map(|(m, _)| m.to_owned()), cwd))
                    .or_default()
                    .push(addr.clone());
            } else if let Some(last) = last {
                last.busy = busy;
            }
        }
        self.directories
            .checked
            .retain(|a, _| self.inventory.live.contains_key(a));
        // Refresh unnamed spaces when a terminal moves.
        if moved {
            self.save_layout_changes();
        }
        // Once per machine and folder, however many terminals are there.
        for ((on, cwd), addrs) in todo {
            let home = home.clone();
            cx.spawn(async move |this, cx| {
                let asked = cwd.clone();
                let (info, repo) = cx
                    .background_executor()
                    .spawn(async move { folder_info(&asked, &home, on.as_deref()) })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    let mut changed = false;
                    // Not one that moved on meanwhile: its own answer is coming.
                    for addr in addrs
                        .into_iter()
                        .filter(|a| this.directories.cwds.get(a) == Some(&cwd))
                    {
                        if let Some(check) = this.directories.checked.get_mut(&addr) {
                            check.repo = repo;
                        }
                        if this.model.folder_info.get(&addr) != Some(&info) {
                            this.model.folder_info.insert(addr, info.clone());
                            changed = true;
                        }
                    }
                    if changed {
                        this.publish_snapshot(cx);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    /// The folder new terminals in `space` start in: where its shown tab's focused
    /// pane is now (Herdr's "follow"), else the folder the space was made in.
    pub(in crate::window) fn folder_for(&self, space: &str) -> String {
        let p = self.model.space(space);
        let here = p
            .and_then(|p| p.active_tab())
            .and_then(|c| c.focused_pane())
            .and_then(|f| self.model.address_of(&f))
            .and_then(|a| self.directories.cwds.get(&a).cloned());
        here.or_else(|| p.map(|p| p.folder.clone()))
            .unwrap_or_else(crate::window::home)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_folder_is_asked_again_only_when_its_answer_could_have_changed() {
        use super::{FOLDER_FALLBACK, recheck};
        use crate::window::FolderCheck;
        use std::time::{Duration, Instant};
        let checked = |busy, repo, ago: Duration| FolderCheck {
            at: Instant::now() - ago,
            cwd: "/src".into(),
            busy,
            repo,
        };
        let (now, later) = (Duration::ZERO, FOLDER_FALLBACK + Duration::from_secs(1));
        assert!(recheck(None, "/src", false, false), "never asked");
        assert!(
            !recheck(Some(&checked(false, true, now)), "/src", false, true),
            "nothing happened"
        );
        assert!(
            recheck(Some(&checked(false, true, now)), "/elsewhere", false, false),
            "it moved"
        );
        assert!(
            recheck(Some(&checked(true, true, now)), "/src", false, false),
            "a command or turn ended"
        );
        assert!(
            !recheck(Some(&checked(false, true, now)), "/src", true, true),
            "one started"
        );
        assert!(
            recheck(Some(&checked(false, true, later)), "/src", false, true),
            "a repo, a minute on, in front"
        );
        assert!(
            !recheck(Some(&checked(false, true, later)), "/src", false, false),
            "not while the window is behind"
        );
        assert!(
            !recheck(Some(&checked(false, false, later)), "/src", false, true),
            "not a repo: never on a timer"
        );
    }

    #[test]
    fn busy_is_an_agent_working_or_a_program_in_front_of_the_shell() {
        let rec = |status: &str, shell: bool, agent: bool| serde_json::json!({ "status": status, "program": { "shell": shell, "agent": agent } });
        assert!(super::busy(&rec("working", false, true)), "an agent's turn");
        assert!(
            !super::busy(&rec("done", false, true)),
            "an agent started from a shell, its turn over"
        );
        assert!(
            super::busy(&rec("", false, false)),
            "vim in front of the shell"
        );
        assert!(!super::busy(&rec("", true, false)), "the shell's prompt");
    }
}
