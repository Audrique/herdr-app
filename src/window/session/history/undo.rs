use crate::model;
use crate::window::session::history;
use crate::window::{AppWindow, TerminalChange};
use gpui::*;
use history::{Label, STALE, Undo};
use serde_json::{Value, json};

impl AppWindow {
    pub(in crate::window) fn action_target(
        &self,
        name: &str,
        args: &Value,
    ) -> Option<(model::Space, Option<String>)> {
        let target = match name {
            "tab.new" => {
                return Some((
                    match Self::text_arg(args, "space") {
                        Some(id) => self.model.space(id),
                        None => self.model.active_space(),
                    }?
                    .clone(),
                    None,
                ));
            }
            "terminal.open" => return Some((self.model.active_space()?.clone(), None)),
            "tab.rename" | "tab.move" | "tab.close" | "tab.settle" | "tab.unsettle" => {
                Self::string_arg(args, "id")
                    .or_else(|| self.model.active_tab().map(|t| t.id.clone()))?
            }
            "pane.rename" | "pane.close" | "pane.swap" | "pane.resize" | "pane.zoom"
            | "pane.split" => {
                Self::string_arg(args, "pane").or_else(|| self.model.focused_pane())?
            }
            _ => return None,
        };
        Some((self.model.space_of(&target)?.clone(), Some(target)))
    }

    pub(in crate::window) fn show_history(
        &mut self,
        recently_closed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlays.iter().any(|o| o.id == "history") {
            self.close_overlay("history", window, cx);
            return;
        }
        let rows = self.history.rows(|undo| self.undo_available(undo));
        let spec = json!({"mod":"frame-history","kind":"dialog","width":640,"height":0.72,"props":{"rows":rows, "closed":self.closed.rows(), "recentlyClosed":recently_closed}});
        self.open_overlay("history".into(), spec, window, cx);
    }

    fn undo_available(&self, undo: &Undo) -> bool {
        let live = |address: &str| {
            !self.terminal_changes.closing.contains_key(address)
                && !self.terminal_changes.changing.contains(address)
        };
        match undo {
            Undo::RenameSpace {
                id, machine, after, ..
            } => {
                self.model
                    .space(id)
                    .is_some_and(|s| s.machine == *machine && s.name == *after)
                    && self.require_document(machine.as_deref()).is_ok()
            }
            Undo::MoveSpace { id, after, .. } => {
                history::spaces(&self.model) == *after
                    && self
                        .require_document(self.machine_of(id).as_deref())
                        .is_ok()
            }
            Undo::Label(label) => {
                live(&label.address)
                    && self
                        .inventory
                        .live
                        .get(&label.address)
                        .is_some_and(|r| label.matches(r))
            }
            Undo::Layout(layout) => {
                self.require_document(layout.machine.as_deref()).is_ok()
                    && layout.valid(&self.model)
                    && layout.placement.as_ref().is_none_or(|p| {
                        live(&p.address)
                            && self
                                .inventory
                                .live
                                .get(&p.address)
                                .is_some_and(|r| layout.matches_core(r))
                    })
            }
        }
    }

    pub(in crate::window) fn undo_action(
        &mut self,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let id = match args.get("entry") {
            Some(value) => value.as_u64().ok_or(STALE)?,
            None => self
                .history
                .latest(|undo| self.undo_available(undo))
                .ok_or("Nothing to undo")?,
        };
        let undo = self.history.get(id)?;
        if !self.undo_available(&undo) {
            return Err(STALE.into());
        }
        match undo {
            Undo::RenameSpace {
                id: space, before, ..
            } => {
                self.model.space_mut(&space).ok_or(STALE)?.name = before;
                self.history.done(id);
            }
            Undo::MoveSpace {
                id: space, index, ..
            } => {
                if !self.model.move_space(&space, index) {
                    return Err(STALE.into());
                }
                self.history.done(id);
            }
            Undo::Label(label) => {
                self.change_agent_label(
                    &label.address,
                    label.key,
                    &label.before,
                    Some((id, label.clone())),
                    window,
                    cx,
                );
            }
            Undo::Layout(layout) => {
                if let Some(warning) = layout.warning
                    && args["confirmed"] != true
                {
                    let target = layout
                        .placement
                        .as_ref()
                        .map(|p| &p.address)
                        .unwrap_or(&layout.tab);
                    self.confirm(
                        &format!("Undo placement · {target}?"),
                        warning,
                        "app.undo",
                        json!({"entry":id,"confirmed":true}),
                        window,
                        cx,
                    );
                    return Ok(());
                }
                if let Some(p) = &layout.placement {
                    self.start_terminal_change(
                        p.address.clone(),
                        TerminalChange::Undo { entry: id, layout },
                        window,
                        cx,
                    );
                } else {
                    layout.restore(&mut self.model)?;
                    self.history.done(id);
                }
            }
        }
        Ok(())
    }

    // Read the actual previous label from Core, not a possibly delayed list event.
    pub(in crate::window) fn change_agent_label(
        &mut self,
        address: &str,
        key: &'static str,
        value: &str,
        undo: Option<(u64, Label)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (address, after) = (address.to_owned(), value.to_owned());
        let core = self.core.clone();
        let generation = self.core_generation;
        let entry = undo.as_ref().map(|(id, _)| *id);
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let record = core.call("terminal.get", json!({"terminal":address}))?;
                    anyhow::ensure!(
                        record["state"] == "live"
                            && undo
                                .as_ref()
                                .is_none_or(|(_, label)| label.matches(&record)),
                        STALE
                    );
                    let before = record["labels"][key]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned();
                    if before == after {
                        return anyhow::Ok(None);
                    }
                    core.call(
                        "terminal.label",
                        json!({"terminal":address,"labels":{(key):after}}),
                    )?;
                    anyhow::Ok(Some((
                        address,
                        record["created_ms"].as_u64(),
                        before,
                        after,
                    )))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if generation != this.core_generation {
                    return;
                }
                match result {
                    Err(e) => {
                        this.layout_notice("Could not change agent", &format!("{e:#}"), window, cx)
                    }
                    Ok(None) => {}
                    Ok(Some((address, created, before, after))) => {
                        if let Some(id) = entry {
                            this.history.done(id);
                            return;
                        }
                        let action = if key == Self::AGENT_NAME_LABEL {
                            format!(
                                "Rename agent to {}",
                                if after.is_empty() {
                                    "automatic"
                                } else {
                                    &after
                                }
                            )
                        } else if after.is_empty() {
                            "Unpin agent".into()
                        } else {
                            "Pin agent".into()
                        };
                        this.history.push(
                            format!("{action} · {address}"),
                            created.map(|created| {
                                Undo::Label(Label {
                                    address,
                                    created,
                                    key,
                                    before,
                                    after,
                                })
                            }),
                        );
                    }
                }
            });
        })
        .detach();
    }
}
