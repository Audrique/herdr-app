pub(in crate::window) mod dividers;
pub(in crate::window) mod floats;
pub(in crate::window) mod movable;
pub(in crate::window) mod navigation;
pub(in crate::window) mod pane_drag;
mod whistle;

use crate::layout::{Content, Node};
use crate::mods;
use crate::terminal::{TerminalView, scroll_target};
use crate::window::{AppWindow, MountedTerminal, Overlay};
use gpui::*;
use serde_json::{Value, json};

pub(in crate::window) fn remember_pane(history: &mut Vec<String>, id: &str) {
    if history.last().is_some_and(|last| last == id) {
        return;
    }
    history.retain(|pane| pane != id);
    history.push(id.to_owned());
}

pub(in crate::window) fn terminal_block<'a>(
    chrome: &'a Node,
    focused: Option<&str>,
) -> Option<&'a Node> {
    let id = focused?;
    chrome
        .visible_blocks()
        .into_iter()
        .find(|n| n.id == id && n.terminal().is_some())
}

/// The terminal block `id` in a window's layout (an overlay with blocks).
pub(in crate::window) fn overlay_terminal_block<'a>(
    overlays: &'a [Overlay],
    id: Option<&str>,
) -> Option<&'a Node> {
    let id = id?;
    overlays
        .iter()
        .filter_map(|o| o.layout.as_ref())
        .find_map(|l| {
            l.visible_blocks()
                .into_iter()
                .find(|n| n.id == id && n.terminal().is_some())
        })
}

impl AppWindow {
    /// The keyboard never ends up nowhere. When what had it leaves the screen (a
    /// mod hidden but kept alive, a closed pane, a hidden mod focusing itself on a
    /// reload), it goes to the top dialog, else the shown agent or focused pane,
    /// else the window, where the app's keys work.
    pub(in crate::window) fn restore_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = self
            .overlays
            .iter()
            .rev()
            .find(|o| o.kind.modal_keys())
            .map(|o| o.focus.clone());
        // A dialog whose mod already focused something inside it (its input) keeps that:
        // handing the keyboard to the frame would leave typing with nowhere to go.
        if dialog
            .as_ref()
            .is_some_and(|d| d.contains_focused(window, cx))
        {
            return;
        }
        // An explicit handoff ends the mod block's turn with the keyboard.
        if dialog.is_none() && window.focus_was_yielded() {
            self.focused_block = None;
        }
        // A terminal under a fullscreen utility has no GPUI focus path.
        // Keep Whistle reachable until an editor or dialog takes the keys.
        if dialog.is_none() && self.fullscreen_utility() {
            self.focus.focus(window, cx);
            return;
        }
        // A mod block holding the keyboard gets it back (a popup over it closed).
        if dialog.is_none()
            && self
                .focused_block
                .as_ref()
                .is_some_and(|b| self.mod_block_shown(b))
        {
            self.focus.focus(window, cx);
            return self.hand_keyboard();
        }
        let shown = if terminal_block(self.shown_chrome(), self.focused_pane.as_deref()).is_some() {
            self.focused_pane
                .as_deref()
                .and_then(|p| self.pane_focus(p, cx))
        } else if let Some(block) = self.agent_block() {
            self.shown_agent()
                .and_then(|a| self.agent_view(&block, &a))
                .map(|t| t.focus.clone())
        } else if self.shows_tab() {
            self.model
                .focused_pane()
                .and_then(|p| self.pane_focus(&p, cx))
        } else {
            None
        };
        dialog
            .or(shown)
            .unwrap_or_else(|| self.focus.clone())
            .focus(window, cx);
    }

    /// Peeks, floats and swapped-in views own keyboard focus without changing the model pane.
    pub(in crate::window) fn focused_terminal(
        &self,
        window: &Window,
        cx: &App,
    ) -> Option<&MountedTerminal> {
        self.terms
            .values()
            .find(|t| t.view.read(cx).owns_keyboard_focus(window, cx))
            .or_else(|| self.focused_pane.as_deref().and_then(|p| self.pane_term(p)))
            .or_else(|| self.model.focused_pane().and_then(|p| self.pane_term(&p)))
    }

    pub(in crate::window) fn shown_terminal_view(
        &self,
        address: &str,
        window: &Window,
        cx: &App,
    ) -> Result<Entity<TerminalView>, String> {
        if !self.inventory.live.contains_key(address) {
            return Err(format!("no running terminal {address:?}"));
        }

        let own_pane = self.model.pane_of(address);
        // The view the person sees wins over a hidden one, such as a peek over its own tab's pane.
        let best = self
            .terms
            .iter()
            .filter(|(_, t)| t.address == address)
            .max_by_key(|(pane, t)| {
                let view = t.view.read(cx);
                view.display_priority(window, cx, own_pane.as_deref() == Some(pane.as_str()))
            });
        best.map(|(_, t)| t.view.clone()).ok_or_else(|| {
            format!(
                "terminal {address:?} is running but not shown in this window, so it has no view"
            )
        })
    }

    pub(in crate::window) fn scroll_terminal(
        &self,
        args: &Value,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let target = scroll_target(args)?;

        let view = match Self::string_arg(args, "terminal") {
            Some(address) => self.shown_terminal_view(&address, window, cx)?,
            None => self
                .focused_terminal(window, cx)
                .map(|t| t.view.clone())
                .ok_or("no focused terminal to scroll")?,
        };

        view.update(cx, |view, cx| view.scroll_history(target, cx));
        Ok(())
    }

    /// Gives the focused pane the keyboard, unless something other than the
    /// window holds it: a dialog, a mod block, an input.
    pub(in crate::window) fn refocus_pane(&self, window: &mut Window, cx: &mut App) {
        let dialog = self.overlays.iter().any(|o| o.kind.modal_keys());
        let window_holds_keys = window.focused(cx).is_none() || self.focus.is_focused(window);
        if dialog || self.fullscreen_utility() || self.focused_block.is_some() || !window_holds_keys
        {
            return;
        }
        if let Some(f) = self
            .focused_pane
            .as_ref()
            .and_then(|p| self.pane_focus(p, cx))
        {
            f.focus(window, cx);
        }
    }

    pub(in crate::window) fn pane_focus(&self, pane: &str, cx: &App) -> Option<FocusHandle> {
        self.pane_term(pane)
            .map(|t| t.view.read(cx).focus_target(cx))
    }

    /// Runs a keys.json action string: `name`, `name:value` (the value fills
    /// the command's first argument), `send:<text>`, or `<mod>.<command>`.
    pub(in crate::window) fn run_action(
        &mut self,
        action: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // `send:` is only meaningful in a terminal, which handles it before it gets here.
        if !action.starts_with("send:") {
            self.run_key(action, Value::Null, window, cx);
        }
    }

    pub(in crate::window) fn run_key(
        &mut self,
        name: &str,
        args: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::keys::enters_navigation(name)
            && let Some((id, view)) = self.whistle_view(cx)
        {
            if self.whistle_input_yielded(window, cx) {
                return;
            }
            if self.whistle_input(id, window, cx, |window, cx| {
                herdr_shell::ScriptView::dispatch_root_action(&view, name, window, cx)
            }) {
                return;
            }
        }
        if name == "terminal.send_key" && self.host.keyboard.navigating() {
            return;
        }
        // Close the dialog holding the keyboard, not the terminal behind it.
        let implicit_close = match name {
            "tab.close" => Self::text_arg(&args, "id").is_none(),
            "pane.close" => Self::text_arg(&args, "pane").is_none(),
            _ => false,
        };
        if implicit_close && self.overlays.iter().any(|o| o.kind.modal_keys()) {
            self.run("overlay.close", json!({}), window, cx);
        } else if self.host.keyboard.managed()
            && self.overlays.iter().any(|o| o.kind.modal_keys())
            && (matches!(
                name.split_once('.').map(|(prefix, _)| prefix),
                Some("pane" | "tab" | "space" | "layout" | "terminal" | "nix-whistle")
            ) || name == "app.undo")
        {
            // A global binding (including a custom resize chord) must not act on
            // the workspace behind a modal. Explicit run() calls bypass run_key.
        } else {
            // Native shortcuts bypass Whistle's raw-key handler. As with h/j/k/l,
            // a stationary pointer must not override the next keyboard action.
            if self.host.keyboard.navigating()
                && matches!(name.split_once('.'), Some(("pane" | "tab" | "space", _)))
            {
                self.whistle_pane_hover = None;
                for key in ["nix-whistle.space-hover", "nix-whistle.tab-hover"] {
                    mods::set_shared(key.into(), Value::Null);
                }
            }
            self.run(name, args, window, cx);
        }
    }

    /// Until the mod takes the keyboard, the window holds the keys.
    pub(in crate::window) fn focus_block(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.model.tab_of(id).is_some() {
            self.model.focus_pane(id);
            self.focused_pane = None;
        }
        self.focused_block = Some(id.to_owned());
        self.sync_views(window, cx);
        if !self.overlays.iter().any(|o| o.kind.modal_keys()) {
            self.focus.focus(window, cx);
            self.hand_keyboard();
        }
    }

    /// Its copy gets `focus` from `nextCommand()`.
    fn hand_keyboard(&self) {
        if let Some(target) = self
            .focused_block
            .as_ref()
            .and_then(|b| self.copies.get(b)?.shown())
        {
            target.send("focus");
        }
    }

    /// A mod block on screen: in the layout, or a mod pane of the shown tab.
    pub(in crate::window) fn mod_block_shown(&self, id: &str) -> bool {
        self.copies.contains_key(id)
            && (self
                .shown_chrome()
                .visible_blocks()
                .iter()
                .any(|n| n.id == id && matches!(n.content(), Some(Content::Mod { .. })))
                || self
                    .model
                    .active_tab()
                    .is_some_and(|t| t.shown().visible_blocks().iter().any(|n| n.id == id)))
    }

    /// Its mod.json says `"focusable": true` (`go` asks only of visible blocks).
    pub(in crate::window) fn focusable(&self, id: &str) -> bool {
        self.copies
            .get(id)
            .and_then(|c| self.view_mod(&c.inst.name))
            .is_some_and(|f| f.hint.focusable)
    }
}
