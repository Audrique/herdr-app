use crate::layout::{Content, Node, Size as Span};
use crate::mods;
use crate::mods::Instance;
use crate::window::{AppWindow, OverlayKind, workspace_file, write_atomic};
use gpui::*;
use herdr_shell::ShellRuntime;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(in crate::window) struct Reloads {
    pub(in crate::window) restarting: bool,
    pub(in crate::window) last_recovery: Option<Instant>,
    pub(in crate::window) failed_loads: HashSet<String>,
    pub(in crate::window) revisions: RefCell<HashMap<String, crate::workspace::watch::ModStamp>>,
}

/// The share of the script VM's heap ceiling past which a mod edit starts a
/// new VM instead of reloading into the old one (`files_changed`).
pub(in crate::window) const RESTART_MODS_AT: f64 = 0.75;

/// QuickJS reports allocation failures both as exceptions and as host errors.
pub(in crate::window) fn out_of_memory(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        let message = cause.to_string();
        message.contains("out of memory")
            || message.contains("Allocation failed while creating object")
    })
}

impl AppWindow {
    pub(in crate::window) fn recover_mods(
        &mut self,
        names: &BTreeSet<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self
            .reload
            .last_recovery
            .is_some_and(|last| last.elapsed() < Duration::from_secs(60))
            || names
                .iter()
                .all(|name| self.reload.failed_loads.contains(name))
        {
            return false;
        }
        if !self.restart_mods(window, cx) {
            return false;
        }
        self.reload.last_recovery = Some(Instant::now());
        true
    }

    /// The window's mods on a new VM, as when the window opens: every copy
    /// closes on the old one and the shown ones load again, open popups,
    /// dialogs and windows too (toasts close). Hidden copies start fresh when
    /// shown. Terminals, the core and the layout stay.
    pub(in crate::window) fn restart_mods(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let fresh = match ShellRuntime::new() {
            Ok(fresh) => fresh,
            Err(e) => {
                tracing::error!("could not start a new script runtime: {e:#}");
                return false;
            }
        };
        tracing::warn!("mod memory was nearly used up; restarting this window's mods");
        if let Some(events) = &self.file_events {
            fresh.set_source_revision_provider(events.revision_provider());
        }
        // A toast would show (or send) its notification again: it closes.
        let toasts: Vec<String> = self
            .overlays
            .iter()
            .filter(|o| o.kind == OverlayKind::Toast)
            .map(|o| o.id.clone())
            .collect();
        for id in toasts {
            self.remove_overlay(&id, window, cx);
        }
        // An overlay's own mod loads when it opens, not in `sync`: it loads
        // again here, in its frame.
        let reopen: Vec<(String, Instance, bool)> = self
            .overlays
            .iter()
            .filter(|o| o.layout.is_none())
            .filter_map(|o| {
                self.copies
                    .get(&o.slot)
                    .map(|c| (o.slot.clone(), c.inst.clone(), o.fit))
            })
            .collect();
        let slots: Vec<String> = self.copies.keys().cloned().collect();
        for slot in slots {
            self.remove_copy(&slot, window, cx);
        }
        self.runtime = Some(fresh);
        // A failure in the fresh VM gets reported, not retried forever.
        self.reload.restarting = true;
        // The frame takes the keyboard first, as when it opened.
        if let Some(focus) = self
            .overlays
            .iter()
            .rev()
            .find(|o| o.kind.modal_keys())
            .map(|o| o.focus.clone())
        {
            focus.focus(window, cx);
        }
        for (slot, inst, fit) in reopen {
            let copy = self.load_mod_copy(inst, window, cx);
            if fit && let Some(root) = &copy.root {
                root.update(cx, |r, cx| r.set_fit_content(true, cx));
            }
            self.copies.insert(slot, copy);
        }
        self.sync_views(window, cx);
        self.reload.restarting = false;
        if self.copies.values().any(|c| c.error.is_some()) {
            self.reload.last_recovery = Some(Instant::now());
            self.reload.failed_loads.extend(
                self.copies
                    .values()
                    .filter(|c| c.error.is_some())
                    .map(|c| c.inst.name.clone()),
            );
        }
        true
    }

    pub(in crate::window) fn sync_folders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.runtime.is_none() {
            return;
        }
        let found = mods::scan(&self.folders);
        let edited: BTreeSet<String> = found
            .iter()
            .filter_map(|(id, f)| {
                self.folders
                    .get(id)
                    .filter(|old| old.stamp != f.stamp || old.has_view != f.has_view)
                    .map(|_| id.clone())
            })
            .collect();
        let added = found.keys().any(|k| !self.folders.contains_key(k));
        let removed = self.folders.keys().any(|k| !found.contains_key(k));
        self.reload
            .revisions
            .borrow_mut()
            .retain(|name, _| found.contains_key(name));
        self.links
            .errors
            .retain(|name, _| found.contains_key(name) && !edited.contains(name));
        let view_changed = edited
            .iter()
            .any(|name| self.folders[name].has_view != found[name].has_view);
        self.folders = found;
        if added || removed || view_changed {
            self.option_projection_dirty = true;
        }

        // Copies that failed get another try when their folder changes; loaded ones hot-reload.
        let retry: Vec<String> = self
            .copies
            .iter()
            .filter(|(_, c)| c.root.is_none() && (edited.contains(&c.inst.name) || added))
            .map(|(s, _)| s.clone())
            .collect();
        for slot in &retry {
            self.copies.remove(slot);
        }
        // A mod seen for the first time goes where it asked (unless the layout already shows it).
        let seen_before = self.seen.len();
        let shipped = self.layout_name == crate::workspace::MAIN;
        let mut layout_changed = false;
        for (id, f) in &self.folders {
            let edge = f.hint.dock_edge();
            if !f.has_view || (shipped && edge.is_some()) || !self.seen.insert(id.clone()) {
                continue;
            }
            let Some(edge) = edge else {
                continue;
            };
            let shown = self
                .chrome
                .walk()
                .iter()
                .any(|n| matches!(n.content(), Some(Content::Mod { name, .. }) if name == id));
            if !shown {
                let mut block = Node::block(
                    crate::model::fresh_id("b", None),
                    Content::Mod {
                        name: id.clone(),
                        props: Value::Null,
                    },
                );
                block.size = Some(Span::Px {
                    px: f.hint.size.unwrap_or(320.0),
                });
                let wrapper = crate::model::fresh_id("r", None);
                self.chrome.dock(block, edge, wrapper);
                layout_changed = true;
            }
        }
        if layout_changed {
            self.option_projection_dirty = true;
        }
        if self.seen.len() != seen_before {
            write_atomic(
                &workspace_file("seen.json"),
                &serde_json::to_string(&self.seen).unwrap_or_default(),
            );
        }
        if !retry.is_empty()
            || added
            || removed
            || view_changed
            || layout_changed
            || self.unseen_link_handlers().next().is_some()
        {
            self.sync_views(window, cx);
        } else {
            self.refresh_link_handlers();
            if !edited.is_empty() {
                cx.notify();
            }
        }
    }
}
