use crate::layout::Node;
use crate::window::{AppWindow, QUITTING, notify_recoveries, workspace_file, write_atomic};
use crate::{layout_sync, mods};
use gpui::*;
use serde_json::json;
use std::path::PathBuf;

pub(in crate::window) fn layout_path(name: &str) -> PathBuf {
    workspace_file(&format!("layouts/{name}.json"))
}

pub(in crate::window) fn state_path(name: &str) -> PathBuf {
    workspace_file(&format!("layouts/.state/{name}.json"))
}

/// The clicks on a layout (layout_sync.rs), none if unreadable.
pub(in crate::window) fn read_state(name: &str) -> layout_sync::State {
    std::fs::read_to_string(state_path(name))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn state_text(s: &layout_sync::State) -> String {
    serde_json::to_string_pretty(s).unwrap_or_default() + "\n"
}

pub(in crate::window) fn install_layouts(host: &mods::WindowHost) {
    match crate::workspace::install_layouts() {
        Ok(recovered) => notify_recoveries(host, recovered),
        Err(error) => tracing::warn!("cannot install layouts: {error}"),
    }
}

impl AppWindow {
    pub(in crate::window) fn load_initial_layout(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Old homes can still name a retired layout in shared.json. Never open
        // it, or any of its mods, during startup.
        let name = self.layout_name.clone();
        self.load_layout(&name);
        self.read_config(cx);
        self.apply_look(window, cx);
    }

    /// Makes `name` the shown layout (its file, or its default if missing or
    /// broken), with the person's clicks on it.
    pub(in crate::window) fn load_layout(&mut self, name: &str) {
        self.reset_divider_interaction();
        self.layout_name = name.to_owned();
        self.links.failed_enrollments.clear();
        self.written_layout.clear();
        let mut from_file = false;
        // A file that's there but broken or unreadable is shown as shipped for
        // now and never written to (nor its clicks) until it's fixed.
        self.layout_file_ok = true;
        let mut chrome = match std::fs::read_to_string(layout_path(name)) {
            Ok(text) => match serde_json::from_str::<Node>(&text) {
                Ok(n) => {
                    self.written_layout = text;
                    from_file = true;
                    self.report_skipped_layout_options(&n);
                    n
                }
                Err(e) => {
                    self.report_layout(&e.to_string());
                    self.layout_file_ok = false;
                    crate::workspace::main_layout()
                }
            },
            Err(e) => {
                self.layout_file_ok = e.kind() == std::io::ErrorKind::NotFound;
                crate::workspace::main_layout()
            }
        };
        if from_file {
            self.persist_node_ids(&mut chrome);
        } else {
            chrome.fill_ids(&mut || crate::model::fresh_id("n", None));
        }
        self.file_chrome = chrome.clone();
        let mut state = read_state(name);
        if self.layout_file_ok {
            // Clicks on fields the file changed since (an edit while the app
            // was closed or another layout showed, an update) give way.
            state.forget_since_saved(&chrome);
        }
        state.apply(&mut chrome);
        *self.chrome_mut() = chrome;
        self.refresh_option_projection();
        self.written_state.clear();
        if self.layout_file_ok {
            self.write_state(&state);
        }
        mods::set_shared("layout".into(), json!(name));
    }

    pub(in crate::window) fn report_skipped_layout_options(&self, layout: &Node) {
        let path = workspace_file("layout.error");
        let skipped: Vec<_> = layout.skipped_options().collect();
        if skipped.is_empty() {
            let _ = std::fs::remove_file(path);
        } else {
            let message = format!(
                "layouts/{}.json: {}\n",
                self.layout_name,
                skipped.join("; ")
            );
            tracing::warn!("{}", message.trim_end());
            let _ = std::fs::write(path, message);
        }
    }

    pub(in crate::window) fn report_layout(&self, message: &str) {
        let name = &self.layout_name;
        tracing::warn!("layouts/{name}.json not applied: {message}");
        let _ = std::fs::write(
            workspace_file("layout.error"),
            format!("layouts/{name}.json was not applied: {message}\n"),
        );
    }

    pub(in crate::window) fn check_layout_file(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(text) = std::fs::read_to_string(layout_path(&self.layout_name)) else {
            return;
        };
        if text == self.written_layout {
            return;
        }
        self.links.failed_enrollments.clear();
        match serde_json::from_str::<Node>(&text) {
            Ok(mut n) => {
                self.written_layout = text;
                let was_broken = !self.layout_file_ok;
                self.layout_file_ok = true;
                self.persist_node_ids(&mut n);
                // What the file now sets on purpose wins over a click on it.
                // Coming back from a broken file, the clicks are the saved ones
                // (what showed meanwhile was only the shipped stand-in).
                let state = if was_broken {
                    let mut s = read_state(&self.layout_name);
                    s.forget_since_saved(&n);
                    s
                } else {
                    let mut s = layout_sync::State::between(&self.file_chrome, &self.chrome);
                    s.forget_edited(&self.file_chrome, &n);
                    s
                };
                self.reset_divider_interaction();
                self.file_chrome = n.clone();
                *self.chrome_mut() = n;
                state.apply(self.chrome_mut());
                self.write_state(&state);
                self.report_skipped_layout_options(&self.chrome);
                self.apply_look(window, cx);
                self.sync_views(window, cx);
            }
            Err(e) => {
                self.written_layout = text;
                self.layout_file_ok = false;
                self.report_layout(&e.to_string());
            }
        }
    }

    /// Live folders used for unnamed spaces; not restart state.
    fn note_pane_folders(&mut self) {
        let panes: Vec<(String, String)> = self
            .model
            .tabs()
            .flat_map(|c| c.root.terminals())
            .filter_map(|n| Some((n.id.clone(), n.terminal()?.to_owned())))
            .collect();
        self.model
            .pane_folders
            .retain(|p, _| panes.iter().any(|(id, _)| id == p));
        for (pane, addr) in panes {
            if let Some(cwd) = self.directories.cwds.get(&addr) {
                self.model.pane_folders.insert(pane, cwd.clone());
            }
        }
    }

    /// Writes the clicks to the layout's state file and, only when something
    /// else changed (a mod docked, `layout.set`), the layout file.
    pub(in crate::window) fn save_layout_changes(&mut self) {
        // Quitting (also the OS ending the session): programs may end in any
        // order now. Their panes aren't closing; the next start brings them back.
        if QUITTING.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        self.note_pane_folders();
        let state = layout_sync::State::between(&self.file_chrome, &self.chrome);
        if self.layout_file_ok {
            self.write_state(&state);
        }
        self.save_layout();
        self.save_view();
    }

    pub(in crate::window) fn save_layout(&mut self) {
        let edited = layout_sync::without_clicks(&self.file_chrome, &self.chrome);
        if edited != self.file_chrome
            && self.layout_file_ok
            && self.layout_name != crate::workspace::MAIN
        {
            let path = layout_path(&self.layout_name);
            // Someone (an agent) changed the file since we read it: theirs
            // wins; the watcher loads it next.
            let on_disk = std::fs::read_to_string(&path).unwrap_or_default();
            if !self.written_layout.is_empty() && on_disk != self.written_layout {
                tracing::info!(
                    "layouts/{}.json changed meanwhile: not overwritten",
                    self.layout_name
                );
            } else {
                let layout = layout_sync::text_of(&edited);
                if write_atomic(&path, &layout) {
                    self.written_layout = layout;
                    self.file_chrome = edited;
                }
            }
        }
    }

    pub(in crate::window) fn save_view(&mut self) {
        let mut view = crate::mirror::View::capture(&self.model);
        if let Some(saved) = &self.initial_view {
            view.preserve_unloaded(saved, |machine| {
                self.documents
                    .get(machine.unwrap_or(""))
                    .is_some_and(|s| s.document.is_some())
            });
        }
        let view = serde_json::to_string_pretty(&view).unwrap_or_default() + "\n";
        if self.documents.values().any(|s| s.document.is_some())
            && view != self.written_view
            && write_atomic(&workspace_file("view.json"), &view)
        {
            self.written_view = view;
        }
    }

    /// Writes the clicks, with the file they were made on (so a later change
    /// to the file can win over them).
    pub(in crate::window) fn write_state(&mut self, state: &layout_sync::State) {
        let mut state = state.clone();
        if !state.is_empty() {
            state.file = serde_json::to_value(&self.file_chrome).ok();
        }
        let text = state_text(&state);
        if text == self.written_state {
            return;
        }
        let path = state_path(&self.layout_name);
        let ok = if state.is_empty() {
            std::fs::remove_file(&path).is_ok() || !path.exists()
        } else {
            let _ = std::fs::create_dir_all(workspace_file("layouts/.state"));
            write_atomic(&path, &text)
        };
        if ok {
            self.written_state = text;
        }
    }

    /// Gives nodes without an id one and writes it into the file, so clicks
    /// on them (keyed by id) still find them next time.
    fn persist_node_ids(&mut self, n: &mut Node) {
        let before = n.clone();
        // Never one the tree (or yesterday's generated ids in it) already has.
        let taken: std::collections::HashSet<String> =
            n.walk().iter().map(|x| x.id.clone()).collect();
        let mut i = 0;
        n.fill_ids(&mut || loop {
            i += 1;
            let id = format!("node-{i}");
            if !taken.contains(&id) {
                break id;
            }
        });
        if *n != before {
            let text = layout_sync::text_of(n);
            if write_atomic(&layout_path(&self.layout_name), &text) {
                self.written_layout = text;
            }
        }
    }
}
