use crate::layout::{Axis, Content, Node};
use crate::model::Tab;
use crate::window::AppWindow;
use gpui::*;
use serde_json::{Value, json};

impl AppWindow {
    /// Adds a new tab to its space and shows it, or (focus false) leaves what is shown as it is.
    pub(in crate::window) fn add_new_tab(&mut self, space: &str, tab: Tab, focus: bool) {
        if focus {
            self.model.add_tab(space, tab);
            self.model.active = Some(space.to_owned());
        } else {
            self.model.add_tab_unselected(space, tab);
        }
    }

    /// A tab whose only pane is a mod (a file, a board), shown at once unless focus is false.
    pub(in crate::window) fn new_mod_tab(
        &mut self,
        space: Option<String>,
        name: &str,
        m: String,
        props: Value,
        focus: bool,
    ) -> Result<Value, String> {
        let space = self.space_for_tab(space)?;
        if self.view_mod(&m).is_none() {
            return Err(format!("no mod {m:?} in mods/"));
        }
        let machine = self.machine_of(&space);
        self.require_document(machine.as_deref())?;
        let (ctx, pane) = (
            self.model.fresh_id_on("tb", machine.as_deref()),
            self.model.fresh_id_on("p", machine.as_deref()),
        );
        self.add_new_tab(
            &space,
            Tab::with_pane(
                &ctx,
                name.trim(),
                Node::block(pane.clone(), Content::Mod { name: m, props }),
            ),
            focus,
        );
        Ok(json!({ "space": space, "tab": ctx, "pane": pane }))
    }

    /// A mod as a pane beside the target (a viewer next to the shell).
    pub(in crate::window) fn split_mod(
        &mut self,
        pane: Option<String>,
        axis: Axis,
        name: String,
        props: Value,
    ) -> Result<Value, String> {
        let target = pane
            .or_else(|| self.model.focused_pane())
            .ok_or("no pane to split")?;
        if self.model.tab_of(&target).is_none() {
            return Err(format!("no pane {target:?}"));
        }
        if self.view_mod(&name).is_none() {
            return Err(format!("no mod {name:?} in mods/"));
        }
        let machine = self.model.space_of(&target).and_then(|s| s.machine.clone());
        self.require_document(machine.as_deref())?;
        let new = self.model.fresh_id_on("p", machine.as_deref());
        self.model.split_with(
            &target,
            axis,
            Node::block(new.clone(), Content::Mod { name, props }),
        );
        Ok(json!({ "pane": new }))
    }
}
