mod activity;
mod connection;
mod documents;
pub(in crate::window) mod history;
pub(in crate::window) mod launch;
pub(in crate::window) mod terminals;

use crate::window::AppWindow;
pub(in crate::window) use activity::AgentActivity;

impl AppWindow {
    pub(in crate::window) fn require_document(&self, machine: Option<&str>) -> Result<(), String> {
        match self.documents.get(machine.unwrap_or("")) {
            Some(slot) if slot.available => Ok(()),
            Some(slot) => Err(slot.error.clone().unwrap_or_else(|| {
                "This machine's layout is unavailable. Try again when it reconnects.".into()
            })),
            None => Err(match machine {
                Some(m) => format!(
                    "Herdr has no machine called {m}. See hc machine ls; machines added with --temp stay out of Herdr."
                ),
                None => {
                    "This machine's layout is unavailable. Try again when it reconnects.".into()
                }
            }),
        }
    }

    pub(in crate::window) fn machine_of(&self, space: &str) -> Option<String> {
        self.model.space(space).and_then(|p| p.machine.clone())
    }

    pub(in crate::window) fn space_for_tab(&self, space: Option<String>) -> Result<String, String> {
        let space = space
            .or_else(|| self.model.active_space().map(|p| p.id.clone()))
            .ok_or("no space yet: make one first (space.new)")?;
        if self.model.space(&space).is_none() {
            return Err(format!("no space {space:?}"));
        }
        Ok(space)
    }
}
