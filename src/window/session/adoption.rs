use crate::layout::Axis;
use crate::model;
use crate::model::{Model, Tab};
use crate::window::{AppWindow, QUITTING};
use gpui::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Adoption = (String, String, Option<String>);

pub(in crate::window) fn adopt_layouts(
    model: &mut Model,
    mut verified: Vec<Adoption>,
    mut folder: impl FnMut(&str) -> String,
) {
    // Each split uses the last pane. Apply a machine's batch in address order,
    // so the same terminals produce the same document on every screen.
    verified.sort_unstable();
    for (addr, space, tab) in verified {
        adopt_layout(model, &addr, &space, tab.as_deref(), || folder(&addr));
    }
}

// Automatic adoption must produce the same document on every screen.
pub(in crate::window) fn adoption_id(model: &Model, prefix: &str, address: &str) -> String {
    let machine = address.split_once('/').map(|(m, _)| m);
    let terminal = crate::model::local_id(address, machine);
    let base = crate::model::qualify_id(&format!("adopt:{prefix}:{terminal}"), machine);
    let occupied = |id: &str| {
        model.space(id).is_some()
            || model.tab(id).is_some()
            || model.tabs().any(|tab| tab.root.find(id).is_some())
    };
    let mut id = base.clone();
    let mut suffix = 1;
    while occupied(&id) {
        id = format!("{base}:{suffix}");
        suffix += 1;
    }
    id
}

pub(in crate::window) fn adopt_layout(
    model: &mut Model,
    addr: &str,
    space: &str,
    ctx: Option<&str>,
    folder: impl FnOnce() -> String,
) {
    if model.pane_of(addr).is_some() {
        return;
    }

    let pane = adoption_id(model, "p", addr);
    let ctx_id = ctx
        .map(str::to_owned)
        .unwrap_or_else(|| adoption_id(model, "tb", addr));
    if model.space(space).is_none() {
        let active = model.active.clone();
        model.add_space(space, "", &folder(), Tab::new(&ctx_id, "", &pane, addr));
        model.space_mut(space).unwrap().machine = addr.split_once('/').map(|(m, _)| m.to_owned());
        model.active = active.or_else(|| Some(space.to_owned()));
    } else if let Some(target) = model
        .tab(&ctx_id)
        .and_then(|tab| tab.root.panes().last().map(|pane| pane.id.clone()))
    {
        let container = adoption_id(model, "s", addr);
        model.tab_mut(&ctx_id).unwrap().root.split(
            &target,
            Axis::Row,
            model::pane(&pane, addr),
            container,
        );
    } else {
        model.add_tab_unselected(space, Tab::new(&ctx_id, "", &pane, addr));
    }
}

/// Whether the core's record still puts a terminal in this space and tab and
/// it still runs. A listing taken just before it ended still shows it running,
/// and labels outlive the program: putting it back would show a dead pane.
pub(in crate::window) fn adoptable(
    record: &Value,
    space: &str,
    tab: Option<&str>,
    machine: Option<&str>,
) -> bool {
    let label = record
        .pointer("/labels/herdr.space")
        .and_then(Value::as_str);
    let labeled_tab = record
        .pointer("/labels/herdr.tab")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    record["state"] == "live"
        && label == Some(crate::model::local_id(space, machine))
        && labeled_tab == tab.map(|t| crate::model::local_id(t, machine))
}

impl AppWindow {
    /// Keeps the model true to core, on every listing: drops panes whose terminal
    /// is gone (ended while hidden, or while the app was closed) and places
    /// terminals labeled `herdr.space` that aren't shown (started by an
    /// agent, a script, or before a restart). Returns whether anything changed.
    pub(in crate::window) fn reconcile(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // No fresh shells while quitting: the next start brings them back.
        if QUITTING.load(std::sync::atomic::Ordering::SeqCst) {
            return false;
        }
        let missing = self
            .model
            .tabs()
            .flat_map(|c| c.root.terminals())
            .chain(self.chrome.terminals())
            .filter_map(|n| {
                n.terminal()
                    .filter(|a| !self.inventory.live.contains_key(*a) && !self.just_born(a))
                    .map(|a| (n.id.clone(), a.to_owned()))
            })
            .collect::<Vec<_>>();
        if !missing.is_empty() && !self.inventory.checking_closed {
            self.check_closed(missing, window, cx);
        }
        let mut orphans = BTreeMap::<String, Vec<Adoption>>::new();
        for (addr, record) in &self.inventory.live {
            let machine = addr.split_once('/').map(|(m, _)| m);
            let key = machine.unwrap_or("");
            if self.inventory.checking_adoptions.contains(key)
                || self.launches.owns(record)
                || !self.documents.get(key).is_some_and(|s| s.available)
                || self.model.pane_of(addr).is_some()
                || self.terminal_changes.changing.contains(addr)
                || self.terminal_changes.closing.contains_key(addr)
            {
                continue;
            }
            let Some(space) = record
                .pointer("/labels/herdr.space")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let tab = record
                .pointer("/labels/herdr.tab")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            orphans.entry(key.to_owned()).or_default().push((
                addr.clone(),
                crate::model::qualify_id(space, machine),
                tab.map(|t| crate::model::qualify_id(t, machine)),
            ));
        }
        for (machine, orphans) in orphans {
            self.start_adoptions(machine, orphans, window, cx);
        }
        false
    }

    fn start_adoptions(
        &mut self,
        machine: String,
        orphans: Vec<Adoption>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inventory.checking_adoptions.insert(machine.clone());
        let generation = self.core_generation;
        let mut checks = Vec::with_capacity(orphans.len());
        for (addr, space, tab) in orphans {
            self.terminal_changes.changing.insert(addr.clone());
            let core = self.core.clone();
            checks.push(cx.background_executor().spawn(async move {
                let ready = (|| {
                    let record = core.call("terminal.get", json!({"terminal":addr}))?;
                    let machine = addr.split_once('/').map(|(m, _)| m);
                    if !adoptable(&record, &space, tab.as_deref(), machine) {
                        return Ok(false);
                    }
                    if record["keep"].as_bool() != Some(true) {
                        core.call("terminal.keep", json!({"terminal":addr,"keep":true}))?;
                    }
                    anyhow::Ok(true)
                })();
                ((addr, space, tab), matches!(ready, Ok(true)))
            }));
        }
        cx.spawn_in(window, async move |this, cx| {
            let mut checked = Vec::with_capacity(checks.len());
            for check in checks {
                checked.push(check.await);
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.inventory.checking_adoptions.remove(&machine);
                for ((addr, _, _), _) in &checked {
                    this.terminal_changes.changing.remove(addr);
                }
                let on = (!machine.is_empty()).then_some(machine.as_str());
                if generation != this.core_generation
                    || this.draining
                    || this.require_document(on).is_err()
                {
                    return;
                }
                let verified = checked
                    .into_iter()
                    .filter_map(|((addr, space, tab), ready)| {
                        (ready
                            && this.model.pane_of(&addr).is_none()
                            && this.inventory.live.get(&addr).is_some_and(|r| {
                                !this.launches.owns(r) && adoptable(r, &space, tab.as_deref(), on)
                            }))
                        .then_some((addr, space, tab))
                    })
                    .collect::<Vec<_>>();
                if !verified.is_empty() {
                    this.adopt(verified);
                    this.sync_views(window, cx);
                    this.flush_documents(false, window, cx);
                }
            });
        })
        .detach();
    }

    fn adopt(&mut self, verified: Vec<Adoption>) {
        adopt_layouts(&mut self.model, verified, |addr| {
            // Its live folder may not be read yet: the core's record has it.
            let rec = self.inventory.live.get(addr);
            self.directories
                .cwds
                .get(addr)
                .cloned()
                .or_else(|| {
                    rec.and_then(|r| {
                        r.get("foreground")
                            .and_then(|f| f.get("cwd"))
                            .or_else(|| r.get("cwd"))
                    })
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                })
                .unwrap_or_else(|| crate::workspace::home().to_string_lossy().into_owned())
        });
    }
}
