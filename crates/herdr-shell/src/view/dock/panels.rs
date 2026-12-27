use gpui::{
    App, AppContext as _, Context, Empty, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Window, div,
};
use gpui_base::dock::{
    DockArea, Panel, PanelBuildContext, PanelEvent, PanelId, PanelInfo, PanelState, PanelView,
};
use serde_json::Value;
use std::{
    collections::HashSet,
    rc::{Rc, Weak},
    sync::{Arc, Mutex, OnceLock},
};

use crate::view::ScriptView;

pub(crate) fn panel_name(application: &str, panel: &str) -> &'static str {
    intern(&format!("shell:{application}/{panel}"))
}

/// GPUI requires a static panel name. Intern once per qualified name, across
/// copies and reloads, so persisted layout keys stay valid for the process.
fn intern(name: &str) -> &'static str {
    static NAMES: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();

    let mut names = NAMES
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);

    if let Some(interned) = names.get(name) {
        return interned;
    }

    let interned: &'static str = Box::leak(name.to_owned().into_boxed_str());
    names.insert(interned);
    interned
}

#[derive(Clone, Copy)]
pub(crate) struct PanelSettings {
    pub(crate) closable: bool,
    pub(crate) zoomable: bool,
    pub(crate) visible: bool,
}

impl Default for PanelSettings {
    fn default() -> Self {
        Self {
            closable: true,
            zoomable: true,
            visible: true,
        }
    }
}

pub(crate) trait PanelScript {
    fn restore(
        &self,
        data: Option<&Value>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Entity<ScriptView>>;
    fn serialize(&self, view: &Entity<ScriptView>, cx: &App) -> Option<Value>;
    fn release(&self, view: &Entity<ScriptView>, cx: &mut App);
}

enum Body {
    Live {
        view: Entity<ScriptView>,
        // The runtime owns the class. GPUI may keep a panel past VM teardown.
        script: Option<Weak<dyn PanelScript>>,
    },
    // GPUI knows the name, so it cannot use its own unregistered-panel fallback.
    Unavailable(PanelState),
}

pub(crate) struct ScriptPanel {
    name: &'static str,
    body: Body,
    settings: PanelSettings,
    focus_handle: FocusHandle,
}

impl ScriptPanel {
    pub(crate) fn new(
        name: &'static str,
        view: Entity<ScriptView>,
        script: Option<&Rc<dyn PanelScript>>,
        settings: PanelSettings,
        cx: &mut App,
    ) -> Self {
        Self {
            name,
            body: Body::Live {
                view,
                script: script.map(Rc::downgrade),
            },
            settings,
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Panel for ScriptPanel {
    fn panel_name(&self) -> &'static str {
        self.name
    }

    fn visible(&self, _: &App) -> bool {
        self.settings.visible
    }

    fn closable(&self, _: &App) -> bool {
        self.settings.closable
    }

    fn zoomable(&self, _: &App) -> bool {
        self.settings.zoomable
    }

    fn dump(&self, cx: &App) -> PanelState {
        match &self.body {
            Body::Unavailable(saved) => saved.clone(),
            Body::Live { view, script } => {
                let mut state = PanelState::new(self.name);
                if let Some(value) = script
                    .as_ref()
                    .and_then(Weak::upgrade)
                    .and_then(|script| script.serialize(view, cx))
                {
                    state.info = PanelInfo::panel(value);
                }
                state
            }
        }
    }

    fn on_removed(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Body::Live {
            view,
            script: Some(script),
        } = &self.body
            && let Some(script) = script.upgrade()
        {
            script.release(view, cx);
        }
    }
}

impl EventEmitter<PanelEvent> for ScriptPanel {}

impl Focusable for ScriptPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ScriptPanel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        match &self.body {
            Body::Live { view, .. } => div()
                .track_focus(&self.focus_handle)
                .size_full()
                .child(view.clone())
                .into_any_element(),
            Body::Unavailable(_) => Empty.into_any_element(),
        }
    }
}

/// GPUI stores only a resolver. Rebuild under the mount that called load.
pub(crate) fn register_panel(
    name: &'static str,
    resolve: fn(&'static str) -> Option<Rc<dyn PanelScript>>,
    cx: &mut App,
) {
    gpui_base::dock::register_panel(cx, name, move |context: PanelBuildContext, window, cx| {
        let data = match context.info() {
            PanelInfo::Panel(data) if !data.is_null() => Some(data),
            _ => None,
        };
        let panel = cx.new(|cx| {
            if let Some(script) = resolve(name)
                && let Some(view) = script.restore(data, window, cx)
            {
                return ScriptPanel::new(name, view, Some(&script), PanelSettings::default(), cx);
            }
            ScriptPanel {
                name,
                body: Body::Unavailable(context.state().clone()),
                settings: PanelSettings::default(),
                focus_handle: cx.focus_handle(),
            }
        });
        Arc::new(panel) as Arc<dyn PanelView>
    });
}

pub(crate) fn remove_panel(
    area: &Entity<DockArea>,
    panel: PanelId,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(entity) = area
        .read(cx)
        .panel(panel)
        .and_then(|panel| panel.as_any().downcast_ref::<Entity<ScriptPanel>>())
        .cloned()
    {
        area.update(cx, |area, cx| area.remove_panel(entity, window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::window::blank_window;
    use gpui::TestAppContext;
    use gpui_base::dock::{DockAreaState, DockPlacement};

    #[test]
    fn interned_names_are_scoped_to_the_application() {
        let name = panel_name("mail", "inbox");
        assert_eq!(name, "shell:mail/inbox");
        assert!(std::ptr::eq(name, panel_name("mail", "inbox")));
        assert_ne!(name, panel_name("chat", "inbox"));
    }

    #[gpui::test]
    fn an_unavailable_panel_keeps_its_payload_and_can_be_closed(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let mut context = blank_window(cx);
        context.update(|window, cx| {
            let name = panel_name("mail", "drafts");
            register_panel(name, |_| None, cx);
            let area = cx.new(|cx| DockArea::new("workspace", None, window, cx));
            let mut draft = PanelState::new(name);
            draft.info = PanelInfo::panel(serde_json::json!({"subject": "out of office"}));
            let mut tabs = PanelState::new("TabPanel");
            tabs.info = PanelInfo::tabs(0);
            tabs.add_child(draft.clone());
            let saved = DockAreaState {
                center: tabs,
                ..Default::default()
            };
            area.update(cx, |area, cx| area.load(saved, window, cx).unwrap());
            let id = area
                .read(cx)
                .layout(DockPlacement::Center)
                .unwrap()
                .panels()
                .next()
                .unwrap();
            assert_eq!(area.read(cx).panel(id).unwrap().dump(cx), draft);
            remove_panel(&area, id, window, cx);
            assert!(area.read(cx).panel(id).is_none());
        });
    }
}
