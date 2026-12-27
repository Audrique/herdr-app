use crate::window::AppWindow;
use crate::window::views::recovery::{RESTART_MODS_AT, out_of_memory};
use gpui::*;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

fn invalidate_asset(path: &std::path::Path, window: &mut Window, cx: &mut gpui::App) {
    let key = herdr_shell::AppAssets::cache_key(&path.to_string_lossy());
    invalidate_image(&gpui::Resource::Embedded(key.clone()), window, cx);
    window.invalidate_svg(&key);
}

pub(in crate::window) fn invalidate_image(
    resource: &gpui::Resource,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    if let Some(Ok(old)) = cx.cached_asset::<gpui::ImgResourceLoader>(resource) {
        cx.drop_image(old, Some(window));
    }
    cx.remove_asset::<gpui::ImgResourceLoader>(resource);
}

/// The changed paths, plus the files inside changed mod folders (a folder
/// renamed into place arrives as one event). Runs on the UI thread: skips what
/// the watcher ignores (hidden, `node_modules`) and stops at a mod-sized limit.
pub(in crate::window) fn changed_asset_paths(
    home: &std::path::Path,
    changed: &[std::path::PathBuf],
) -> Vec<std::path::PathBuf> {
    const MAX_FILES: usize = 2000;
    let mut paths: std::collections::BTreeSet<_> = changed.iter().cloned().collect();
    let mut seen = std::collections::HashSet::new();
    let mut pending: Vec<_> = changed
        .iter()
        .filter(|p| p.starts_with("mods"))
        .cloned()
        .collect();
    while let Some(path) = pending.pop() {
        // Do not follow symlinks out of the mod folder (or into a cycle).
        if !seen.insert(path.clone())
            || !home
                .join(&path)
                .symlink_metadata()
                .is_ok_and(|m| m.is_dir())
        {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(home.join(&path)) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            let child = path.join(&*name);
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                pending.push(child);
            } else if paths.len() < MAX_FILES {
                paths.insert(child);
            } else {
                return paths.into_iter().collect();
            }
        }
    }
    paths.into_iter().collect()
}

impl AppWindow {
    pub(in crate::window) fn watch_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._tasks.push(cx.spawn_in(window, async move |this, cx| {
            loop {
                if this
                    .update_in(cx, |this, window, cx| this.poll_workspace(window, cx))
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
            }
        }));
        if let Some(events) = &self.file_events {
            let changes = events.changes.clone();
            self._tasks.push(cx.spawn_in(window, async move |this, cx| {
                while changes.recv().await.is_ok() {
                    // An editor's save is several events: take them together.
                    cx.background_executor()
                        .timer(Duration::from_millis(80))
                        .await;
                    if this
                        .update_in(cx, |this, window, cx| {
                            if let Some(events) = &this.file_events {
                                this.files_changed(events.take_changes(), window, cx)
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }
    }

    pub(in crate::window) fn poll_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.flush_documents(false, window, cx);
        if let Some(r) = &self.runtime {
            crate::bench::note_mods(&r.read_metrics());
        }
        // With file events the disk is only checked now and then, in case one
        // was missed.
        self.polls += 1;
        if self.file_events.is_none() || self.polls.is_multiple_of(25) {
            self.reload_config(window, cx);
            self.check_layout_file(window, cx);
            self.sync_folders(window, cx);
        } else if self.polls.is_multiple_of(3)
            && crate::keys::source::read() != self.watched.client_keys
        {
            // Editors may replace a linked dotfile outside the watched directory.
            self.reload_config(window, cx);
        }
        let now = Instant::now();
        let expired: Vec<String> = self
            .overlays
            .iter()
            .filter(|o| o.expires.is_some_and(|e| e <= now))
            .map(|o| o.id.clone())
            .collect();
        for id in expired {
            self.close_overlay(&id, window, cx);
        }
        let active = window.is_window_active();
        if active != self.window_active {
            self.window_active = active;
            if active {
                self.sync_views(window, cx);
            } else {
                self.shared_activity.looked.clear();
            }
            // Tell mods now: render publishes window() too, but a mod it refreshes
            // waits for another frame, which an idle window that just lost focus
            // may not draw for a long time.
            if self.host.snapshots.publish_window(self.window_json(window)) {
                self.refresh_snapshot_mods(cx);
            }
        }
    }

    /// Files people or agents edited: apply what they change.
    pub(in crate::window) fn files_changed(
        &mut self,
        changed: Vec<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for path in changed_asset_paths(&crate::workspace::app_dir(), &changed) {
            invalidate_asset(&path, window, cx);
        }
        if changed
            .iter()
            .any(|path| crate::workspace::watch::config_file(path))
        {
            self.reload_config(window, cx);
        }
        if changed.iter().any(|path| path.starts_with("layouts")) {
            self.check_layout_file(window, cx);
        }
        let changed_mods: BTreeSet<String> = changed
            .iter()
            .filter_map(|p| crate::workspace::watch::mod_of(p))
            .collect();
        let edited: BTreeSet<String> = changed_mods
            .into_iter()
            .filter(|name| {
                let Some(folder) = self.folders.get(name) else {
                    return true;
                };
                self.reload.sources.changed(name, &folder.dir)
            })
            .collect();
        if edited.is_empty() {
            return;
        }
        self.reload
            .failed_loads
            .retain(|name| !edited.contains(name));
        // Copies that load now (a new folder, a fixed failed load) already run the
        // saved code: reloading them too would start them twice.
        let loaded: BTreeSet<u64> = self
            .copies
            .values()
            .filter_map(|c| Some(c.mount.as_ref().ok()?.handle.id))
            .collect();
        let count = self.copies.len();
        self.copies
            .retain(|_, c| c.mount.is_ok() || !edited.contains(&c.inst.name));
        let retry = self.copies.len() != count;
        self.sync_folders(window, cx);
        if retry {
            self.sync_views(window, cx);
        }
        let Some(runtime) = self.runtime.clone() else {
            return;
        };
        // A reload keeps the code it replaces: QuickJS frees evaluated modules
        // only with the whole context. Before the window's VM runs out, start a
        // new one, which also loads the saved code.
        if runtime.memory_share() >= RESTART_MODS_AT
            && self.copies.values().any(|c| {
                edited.contains(&c.inst.name)
                    && c.mount
                        .as_ref()
                        .is_ok_and(|live| loaded.contains(&live.handle.id))
            })
        {
            if self
                .reload
                .last_recovery
                .is_none_or(|last| last.elapsed() >= Duration::from_secs(60))
                && self.copies.values().all(|c| c.error().is_none())
            {
                self.restart_mods(window, cx);
                return;
            }
            if self.recover_mods(&edited, window, cx) {
                return;
            }
        }
        let mut exhausted = BTreeSet::new();
        for copy in self.copies.values_mut() {
            let Ok(live) = &mut copy.mount else { continue };
            if !edited.contains(&copy.inst.name) || !loaded.contains(&live.handle.id) {
                continue;
            }
            let near_limit = runtime.memory_share() >= RESTART_MODS_AT;
            let error = runtime.reload_now(&live.root, window, cx).err();
            if error.as_ref().is_some_and(|e| {
                near_limit || out_of_memory(e) || runtime.memory_share() >= RESTART_MODS_AT
            }) {
                exhausted.insert(copy.inst.name.clone());
            }
            let error = error.map(|e| format!("{e:#}"));
            if let Some(e) = &error {
                tracing::warn!("mod reload failed: {e}");
            }
            live.reload_error = error;
        }
        if !exhausted.is_empty() {
            self.recover_mods(&exhausted, window, cx);
        }
    }
}
