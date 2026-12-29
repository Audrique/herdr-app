use crate::window::render::sheet_fit;
use crate::window::{AppWindow, OverlayKind};
use crate::workspace::settings;
use gpui::*;
use serde_json::{Value, json};

impl AppWindow {
    /// The managed anchor is the only copy that can gate the window's terminals.
    pub(in crate::window) fn whistle_view(
        &self,
        cx: &App,
    ) -> Option<(u64, Entity<herdr_shell::ScriptView>)> {
        let id = self.host.keyboard.owner()?;
        let copy = self
            .copies
            .get("whistle-anchor")?
            .mount
            .as_ref()
            .ok()
            .filter(|c| c.handle.id == id)?;
        let view = copy.root.read(cx).content().clone().downcast().ok()?;
        Some((id, view))
    }

    pub(in crate::window) fn whistle_input_yielded(&self, window: &Window, cx: &App) -> bool {
        self.overlays.iter().any(|o| {
            o.kind.modal_keys()
                || (o.kind == OverlayKind::Window && o.focus.contains_focused(window, cx))
        }) || gpui_base::active_focus_trap(window, cx).is_some()
            || self
                .terms
                .values()
                .any(|t| t.view.read(cx).find_field_focused(window, cx))
            || window
                .context_stack()
                .iter()
                .any(|ctx| ctx.contains("Input") || ctx.contains("WhistleEditor"))
    }

    fn whistle_pane_navigation(&mut self, window: &Window) -> Value {
        // Only a new mouse move may supersede subsequent keyboard navigation.
        let hover = self.whistle_pane_hover.take();
        let Some(tab) = self.model.active_tab() else {
            return Value::Null;
        };
        let focused = tab.focused_node().map(|n| &n.id);
        // Prefer the selection, falling back to split order if hidden or zoomed away.
        let visible: Vec<_> = tab
            .shown()
            .visible_blocks()
            .into_iter()
            .filter(|n| n.is_pane())
            .map(|n| &n.id)
            .collect();
        let pane = visible
            .iter()
            .copied()
            .min_by_key(|id| Some(*id) != focused);
        let edges = focused
            .filter(|pane| self.bounds.borrow().contains_key(*pane))
            .map(|from| {
                json!({
                    "left": self.go_target(from, "left").is_none(),
                    "up": self.go_target(from, "up").is_none(),
                })
            });
        // Layout mods see the saved row, not the narrow-window stack or the
        // actual split geometry. Only expose a passage at the outside edge.
        let chrome = self.shown_chrome();
        let panel = chrome.find("panel").filter(|n| !n.hidden).and_then(|_| {
            let fit = sheet_fit(
                chrome,
                f32::from(window.viewport_size().width) / settings::zoom(),
            )?;
            let direction = if fit.stacked { "down" } else { "right" };
            // pane.go can see the zero-height keyboard anchor *below* the
            // stack. It isn't an intervening split or a selectable panel.
            let adjacent = pane.is_some_and(|id| {
                self.go_target(id, direction)
                    .is_none_or(|target| target == "whistle-anchor")
            });
            // The same layout block can show either navigable launcher
            // controls or a native surface with no internal Whistle rows.
            Some(json!({
                "direction": direction, "adjacent": adjacent,
                "nativeBrowser": self.browser.active().is_some(),
            }))
        });
        let top_right = tab.shown().top_right_pane().map(|n| &n.id);
        let hover = hover.filter(|id| {
            window.is_window_hovered()
                && self
                    .bounds
                    .borrow()
                    .get(id)
                    .is_some_and(|b| b.contains(&window.mouse_position()))
                && visible.contains(&id)
        });
        json!({ "pane": pane, "hover": hover, "visible": visible, "topRight": top_right, "edges": edges, "panel": panel })
    }

    pub(in crate::window) fn whistle_input<R>(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
        dispatch: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        let normal = self.host.keyboard.navigating();
        let navigation = if normal {
            self.whistle_pane_navigation(window)
        } else {
            Value::Null
        };
        let (result, effects) = self.host.dispatch(id, navigation, || dispatch(window, cx));
        for effect in effects {
            self.handle_request(effect, window, cx);
        }
        if normal != self.host.keyboard.navigating() {
            window.refresh();
        }
        result
    }
}
