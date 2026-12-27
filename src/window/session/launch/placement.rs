//! Only a terminal accepted into the layout can advance a session.
use super::{Destination, FreshLaunch, LaunchTarget, StartedTerminal};
use crate::{model::Tab, window::AppWindow};
use serde_json::{Value, json};
use std::time::Instant;

pub(super) struct Placed {
    pub(super) space: String,
    pub(super) pane: String,
    size: Option<(u16, u16)>,
    pub(super) reply: Value,
}

impl Placed {
    pub(super) fn fresh<'a>(&'a self, address: &'a str) -> FreshLaunch<'a> {
        FreshLaunch {
            pane: &self.pane,
            address,
            size: self.size,
        }
    }
}

impl AppWindow {
    pub(super) fn commit_launch(
        &mut self,
        destination: Destination,
        started: &StartedTerminal,
        same_view: bool,
    ) -> Result<Placed, String> {
        let address = started.address.as_str();
        let cwd = started.cwd.as_str();
        let Destination {
            target,
            machine,
            space,
            tab,
            pane,
            focus,
            size,
        } = destination;
        self.require_document(machine.as_deref())?;
        if self.model.pane_of(address).is_some() {
            return Err("the terminal was already placed during launch".into());
        }
        let focus = focus && same_view;
        let result = match target {
            LaunchTarget::Space { name, tab_name } => {
                let first_tab = Tab::new(&tab, &tab_name, &pane, address);
                if focus {
                    self.model.add_space(&space, &name, cwd, first_tab)
                } else {
                    self.model.add_space_unshown(&space, &name, cwd, first_tab)
                }
                if let Some(new_space) = self.model.space_mut(&space) {
                    new_space.machine = machine;
                }
                json!({ "space": space, "tab": tab, "terminal": address })
            }
            LaunchTarget::Tab { name } => {
                if self
                    .model
                    .space(&space)
                    .is_none_or(|s| s.machine != machine)
                {
                    return Err("the target space changed during launch".into());
                }
                self.add_new_tab(&space, Tab::new(&tab, &name, &pane, address), focus);
                json!({ "space": space, "tab": tab, "terminal": address })
            }
            LaunchTarget::Split { target, axis } => {
                let Some(target_space) = self.model.space_of(&target).filter(|s| s.id == space)
                else {
                    return Err("the target pane changed during launch".into());
                };
                self.require_document(target_space.machine.as_deref())?;
                if self.model.tab_of(&target).is_none_or(|t| t.id != tab)
                    || self.split_machine(self.model.address_of(&target).as_deref(), &space)
                        != machine
                {
                    return Err("the target pane changed during launch".into());
                }
                let split = if focus {
                    self.model.split(&target, axis, &pane, address)
                } else {
                    self.model
                        .split_terminal_unfocused(&target, axis, &pane, address)
                };
                if !split {
                    return Err("the target pane changed during launch".into());
                }
                json!({ "pane": pane, "terminal": address })
            }
        };
        self.inventory
            .born
            .borrow_mut()
            .insert(address.to_owned(), Instant::now());
        // Follow the launch folder until the first live folder report arrives.
        if !cwd.is_empty() {
            self.directories
                .cwds
                .insert(address.to_owned(), cwd.to_owned());
        }
        Ok(Placed {
            space,
            pane,
            size,
            reply: result,
        })
    }
}
