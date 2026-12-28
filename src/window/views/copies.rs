use super::{
    recovery::{RESTART_MODS_AT, out_of_memory},
    slots,
};
use crate::mods::{CopyHandle, Instance};
use crate::window::AppWindow;
use gpui::{Context, Entity, Window};
use herdr_shell::{ShellRoot, Watcher};
use std::{
    collections::{BTreeSet, HashMap},
    rc::Rc,
    time::Duration,
};

pub(in crate::window) struct MountedMod {
    pub inst: Instance,
    pub mount: Result<LiveMod, String>,
}

pub(in crate::window) struct LiveMod {
    pub root: Entity<ShellRoot>,
    pub handle: CopyHandle,
    // A failed reload keeps the last working view and its command target.
    pub reload_error: Option<String>,
    shown: bool,
    _watch: Option<Watcher>,
}

impl MountedMod {
    pub fn root(&self) -> Option<&Entity<ShellRoot>> {
        self.mount.as_ref().ok().map(|live| &live.root)
    }

    pub fn shown(&self) -> Option<&CopyHandle> {
        self.mount
            .as_ref()
            .ok()
            .filter(|live| live.shown)
            .map(|live| &live.handle)
    }

    pub fn error(&self) -> Option<&str> {
        match &self.mount {
            Ok(live) => live.reload_error.as_deref(),
            Err(error) => Some(error),
        }
    }
}

impl AppWindow {
    pub(in crate::window) fn send_mod_command(&self, name: &str, command: &str) -> bool {
        let mut delivered = false;
        for copy in self.copies.values().filter(|copy| copy.inst.name == name) {
            if let Some(target) = copy.shown() {
                delivered |= target.send(command);
            }
        }
        delivered
    }

    pub(in crate::window) fn publish_shown_copies(&mut self) {
        self.mark_shown(&self.mod_slots(slots::Copies::Shown));
    }

    fn mark_shown(&mut self, shown: &HashMap<String, Instance>) {
        for (slot, copy) in &mut self.copies {
            if let Ok(live) = &mut copy.mount {
                live.shown = shown.get(slot) == Some(&copy.inst);
            }
        }
        let owner = if self.layout_name == "main" && cfg!(target_os = "linux") {
            self.copies
                .get("whistle-anchor")
                .filter(|c| c.inst.name == "nix-whistle")
                .and_then(MountedMod::shown)
                .map(|c| c.id)
        } else {
            None
        };
        self.host.keyboard.select(owner);
    }

    pub(super) fn sync_mod_copies(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owned = self.mod_slots(slots::Copies::Retained);
        let gone: Vec<_> = self
            .copies
            .iter()
            .filter(|(slot, copy)| owned.get(*slot).is_none_or(|inst| *inst != copy.inst))
            .map(|(slot, _)| slot.clone())
            .collect();
        for slot in gone {
            self.remove_copy(&slot, window, cx);
        }

        let shown = self.mod_slots(slots::Copies::Shown);
        for (slot, inst) in &shown {
            if !self.copies.contains_key(slot) {
                let copy = self.load_mod_copy(inst.clone(), window, cx);
                if slot.starts_with("float:")
                    && let Some(root) = copy.root()
                {
                    root.update(cx, |r, cx| r.set_fit_content(true, cx));
                }
                self.copies.insert(slot.clone(), copy);
            }
        }
        self.mark_shown(&shown);
    }

    /// Another layout: its mods start fresh. Pane mods (they belong to their
    /// tab) and overlays stay.
    pub(in crate::window) fn drop_layout_copies(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let gone: Vec<_> = self
            .copies
            .keys()
            .filter(|s| {
                self.model.tab_of(s).is_none()
                    && !self.overlays.iter().any(|o| {
                        o.slot == **s || o.layout.as_ref().is_some_and(|l| l.find(s).is_some())
                    })
            })
            .cloned()
            .collect();
        for slot in gone {
            self.remove_copy(&slot, window, cx);
        }
    }

    pub(in crate::window) fn remove_copy(
        &mut self,
        slot: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(copy) = self.copies.remove(slot)
            && let (Some(runtime), Some(root)) = (&self.runtime, copy.root())
        {
            runtime
                .close(
                    root,
                    std::time::Instant::now() + Duration::from_millis(250),
                    window,
                    cx,
                )
                .detach();
        }
    }

    pub(crate) fn close_mods_now(
        &self,
        deadline: std::time::Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(runtime) = &self.runtime else { return };
        self.host.final_cleanup(self.core.clone(), deadline, || {
            for root in self.copies.values().filter_map(MountedMod::root) {
                runtime.close_now(root, deadline, window, cx);
            }
        });
        #[cfg(target_os = "linux")]
        if let Some(session) = &self.browser {
            session.shutdown();
        }
    }

    pub(in crate::window) fn load_mod_copy(
        &self,
        inst: Instance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> MountedMod {
        let mount = self.mount(&inst, window, cx);
        MountedMod { inst, mount }
    }

    fn mount(
        &self,
        inst: &Instance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<LiveMod, String> {
        let runtime = self.runtime.as_ref().ok_or("script runtime unavailable")?;
        let folder = self
            .view_mod(&inst.name)
            .ok_or_else(|| format!("no mod folder ~/.config/herdr-app/mods/{}", inst.name))?;
        let (handle, policy) = self.host.policy_for_copy(inst);
        self.reload.sources.remember(&inst.name, &folder.dir);
        let root = runtime
            .try_load(&folder.dir, policy, window, cx)
            .map_err(|e| {
                tracing::warn!("mod {} failed to load: {e:#}", inst.name);
                if !self.reload.restarting
                    && (out_of_memory(&e) || runtime.memory_share() >= RESTART_MODS_AT)
                {
                    // Finish mounting before retrying all copies. Other failures on
                    // this VM must not restart the replacement again.
                    let failed = Rc::downgrade(runtime);
                    let name = inst.name.clone();
                    cx.defer_in(window, move |this, window, cx| {
                        if failed.upgrade().is_some_and(|failed| {
                            this.runtime
                                .as_ref()
                                .is_some_and(|current| Rc::ptr_eq(&failed, current))
                        }) {
                            this.recover_mods(&BTreeSet::from([name]), window, cx);
                        }
                    });
                }
                format!("{e:#}")
            })?;
        let watch = if self.file_events.is_none() {
            runtime
                .watch(&root, window, cx)
                .map_err(|e| tracing::warn!("{}: no hot reload: {e:#}", inst.name))
                .ok()
        } else {
            None
        };
        Ok(LiveMod {
            root,
            handle,
            _watch: watch,
            shown: false,
            reload_error: None,
        })
    }

    pub(in crate::window) fn refresh_mods(&self, cx: &mut Context<Self>) {
        self.refresh_mods_matching(|_| true, None, cx);
    }

    pub(in crate::window) fn refresh_snapshot_mods(&self, cx: &mut Context<Self>) {
        self.refresh_mods_matching(CopyHandle::snapshot_changed, None, cx);
    }

    pub(in crate::window) fn refresh_mods_matching(
        &self,
        changed: impl Fn(&CopyHandle) -> bool,
        mut window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if let Some(runtime) = &self.runtime {
            for c in self.copies.values() {
                if let Ok(live) = &c.mount
                    && changed(&live.handle)
                {
                    let root = &live.root;
                    let _ = runtime.refresh(root, cx);
                    if let Some(window) = window.as_deref_mut() {
                        let view = root.read(cx).content().entity_id();
                        window.refresh_view_in_prepaint(view);
                        // A mod earlier in the frame may already have used the prior value.
                        cx.defer(move |cx| cx.notify(view));
                    }
                }
            }
        }
    }
}
