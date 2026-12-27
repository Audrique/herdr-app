//! The queued edit runs after QuickJS unlocks. Its view token can only
//! be resolved now, and the original area may already have been released.
use crate::{
    ShellRuntime,
    runtime::entities::EntityHandle,
    view::dock::{self, PanelSettings, ScriptPanel},
};
use gpui::{App, AppContext as _, Window, px};
use gpui_base::dock::{DockAreaState, DockPlacement, PanelId};

pub(in crate::quickjs) enum DockEdit {
    Load(Box<DockAreaState>),
    AddPanel {
        view: u32,
        name: &'static str,
        placement: DockPlacement,
        size: Option<f32>,
        settings: PanelSettings,
    },
    RemovePanel(PanelId),
}

impl DockEdit {
    pub(super) fn apply(
        self,
        runtime: &ShellRuntime,
        dock: EntityHandle,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<()> {
        let area = runtime.entities().dock(dock).ok_or_else(|| {
            anyhow::anyhow!("this dock area was released before an edit to it could be applied")
        })?;
        match self {
            Self::Load(state) => area
                .update(cx, |area, cx| area.load(*state, window, cx))
                .map_err(|error| anyhow::anyhow!("{error}")),
            Self::AddPanel {
                view,
                name,
                placement,
                size,
                settings,
            } => {
                let body = runtime
                    .nested_view_for_token(view)
                    .and_then(|handle| runtime.entities().view(handle))
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                            "add_panel(view, options) expects a live view from cx.new(Class)"
                        )
                    })?;
                let script = runtime.panel_script(name);
                let panel =
                    cx.new(|cx| ScriptPanel::new(name, body, script.as_ref(), settings, cx));
                area.update(cx, |area, cx| {
                    area.add_panel(panel, placement, size.map(px), window, cx)
                });
                Ok(())
            }
            Self::RemovePanel(panel) => {
                dock::remove_panel(&area, panel, window, cx);
                Ok(())
            }
        }
    }
}
