pub(in crate::window) mod copies;
pub(in crate::window) mod links;
pub(in crate::window) mod notifications;
pub(in crate::window) mod overlays;
pub(in crate::window) mod recovery;
pub(in crate::window) mod slots;
mod snapshots;

use crate::mods::Found;
use crate::terminal::{TerminalEvent, TerminalView};
use crate::window::input::{remember_pane, terminal_block};
use crate::window::session::launch::FreshLaunch;
use crate::window::{AppWindow, MountedTerminal, SWAP};
use gpui::*;
use serde_json::{Value, json};

impl AppWindow {
    /// Creates what's visible, drops what isn't, publishes state, saves, focuses.
    pub(in crate::window) fn sync_views(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_with_launch(None, window, cx);
    }

    pub(in crate::window) fn sync_with_launch(
        &mut self,
        launch: Option<FreshLaunch<'_>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.enroll_link_handlers();
        if self.option_projection_dirty {
            let look = self.shown_chrome().look.clone();
            self.refresh_option_projection();
            if self.shown_chrome().look != look {
                self.apply_look(window, cx);
            }
        }
        let changed =
            self.publish_layout_options() | self.host.snapshots.publish_layout(&self.chrome);
        if changed {
            self.refresh_snapshot_mods(cx);
        }
        self.refresh_link_handlers();
        self.model.order_spaces();
        let (model, live) = (&self.model, &self.inventory.live);
        self.swapped
            .retain(|p, a| model.address_of(p).is_some() && live.contains_key(a));
        let slots::Terminals {
            mut terms,
            displayed,
        } = self.visible_terminals();
        for (id, t) in &self.terms {
            if !displayed.contains(id) {
                t.view.update(cx, |v, _| v.blur());
            }
        }
        // Every tab's terminals stay attached (only visible ones are drawn): tab
        // switches are instant and kitty images survive, which a repaint can't bring back.
        let mut want_terms = displayed.clone();
        for c in self.model.tabs() {
            for n in c.root.terminals() {
                if let Some(a) = n.terminal()
                    && want_terms.insert(n.id.clone())
                {
                    terms.push((n.id.clone(), a.to_owned()));
                }
            }
        }
        for (id, address) in terms {
            if self.terms.get(&id).is_some_and(|t| t.address == address) {
                continue;
            }
            let rec = self.inventory.live.get(&address);
            let dim = |k: &str, d: u64| {
                rec.and_then(|r| r.get(k))
                    .and_then(Value::as_u64)
                    .unwrap_or(d) as u16
            };
            let fresh = launch
                .as_ref()
                .filter(|l| l.pane == id && l.address == address);
            let size_hint = fresh
                .and_then(|l| l.size)
                .unwrap_or_else(|| (dim("cols", 120), dim("rows", 40)));
            let view = cx.new(|cx| {
                let mut view = TerminalView::attach_with_mode(
                    self.core.clone(),
                    address.clone(),
                    size_hint,
                    fresh.is_none(),
                    cx,
                );
                if !displayed.contains(&id) {
                    view.blur();
                }
                view
            });
            self.refresh_pane_context(&view, &address, cx);
            self.host.snapshots.track_pane_view(id.clone(), &view);
            let (block, addr) = (id.clone(), address.clone());
            let sub = cx.subscribe_in(
                &view,
                window,
                move |this, _, ev: &TerminalEvent, window, cx| match ev {
                    TerminalEvent::Clicked => {
                        if this.host.keyboard.navigating()
                            && !this.whistle_input_yielded(window, cx)
                            && let Some((id, view)) = this.whistle_view(cx)
                        {
                            this.whistle_input(id, window, cx, |window, cx| {
                                herdr_shell::ScriptView::dispatch_root_action(
                                    &view,
                                    "whistle.select-terminal",
                                    window,
                                    cx,
                                );
                            });
                        }
                    }
                    TerminalEvent::Peek(address) => this.peek_terminal(address, window, cx),
                    TerminalEvent::Link(click) => {
                        this.handle_link(&block, &addr, click, window, cx)
                    }
                    TerminalEvent::TitleChanged => this.publish_snapshot(cx),
                    TerminalEvent::ScrollChanged => {
                        this.host.snapshots.panes_scrolled();
                        this.refresh_snapshot_mods(cx);
                    }
                    TerminalEvent::SelectionChanged => this.publish_selection(&addr, window, cx),
                    TerminalEvent::Ended => this.terminal_ended(&block, window, cx),
                    TerminalEvent::ContextMenu(at) => this.open_menu(
                        "pane",
                        json!({ "pane": block.trim_end_matches(SWAP), "terminal": addr }),
                        Some(*at),
                        window,
                        cx,
                    ),
                    TerminalEvent::DropUnavailable(body) => {
                        this.info_notice("File drop unavailable", body, window, cx)
                    }
                    TerminalEvent::TransferFailed { title, body } => {
                        this.error_notice(title, body, window, cx)
                    }
                },
            );
            let focus = view.read(cx).focus_handle().clone();
            if let Some(previous) = self.terms.insert(
                id,
                MountedTerminal {
                    view,
                    address,
                    focus,
                    _sub: sub,
                },
            ) {
                self.publish_selection(&previous.address, window, cx);
            }
        }
        let gone: Vec<String> = self
            .terms
            .keys()
            .filter(|id| !want_terms.contains(*id))
            .cloned()
            .collect();
        for id in gone {
            if let Some(t) = self.terms.remove(&id) {
                self.host.snapshots.untrack_pane_view(&id);
                t.view.read(cx).detach();
                self.publish_selection(&t.address, window, cx);
            }
        }

        self.sync_mod_copies(window, cx);

        // Keyboard to the focused pane when it changes (never steal it from an open dialog).
        let model_pane = self.model.focused_pane();
        let block = terminal_block(self.shown_chrome(), self.focused_pane.as_deref());
        let focused = if block.is_some() && model_pane == self.synced_model_pane {
            self.focused_pane.clone()
        } else {
            model_pane.clone()
        };
        let pane_changed = focused != self.focused_pane;
        // A pane focused some other way, or the block leaving, ends it.
        if (pane_changed && self.focused_block != focused)
            || self
                .focused_block
                .as_ref()
                .is_some_and(|b| !self.mod_block_shown(b))
        {
            self.focused_block = None;
        }
        // Mod blocks too, so `pane.go` goes back to a mod it came from.
        self.pane_history.retain(|id| {
            self.copies.contains_key(id)
                || self
                    .model
                    .spaces
                    .iter()
                    .any(|s| s.tabs.iter().any(|t| t.root.find(id).is_some()))
        });
        if let Some(id) = self.focused_block.as_ref().or(model_pane.as_ref()) {
            remember_pane(&mut self.pane_history, id);
        }
        self.synced_model_pane = model_pane;
        self.focused_pane = focused.clone();
        let no_dialog = !self.overlays.iter().any(|o| o.kind.modal_keys());
        // The tab shown again (`layout.select` back from another stack child): its
        // focused pane gets the keyboard, which went to the window while it was hidden.
        let tab_shown = self.shows_tab();
        let revealed = tab_shown && !self.tab_shown;
        self.tab_shown = tab_shown;
        if terminal_block(self.shown_chrome(), focused.as_deref()).is_some() {
            if pane_changed
                && no_dialog
                && let Some(f) = focused.as_deref().and_then(|p| self.pane_focus(p, cx))
            {
                f.focus(window, cx);
            }
        } else if let Some(block) = self.agent_block() {
            let shown = self.shown_agent();
            if shown != self.agent_focused || pane_changed {
                self.agent_focused = shown.clone();
                if no_dialog && let Some(t) = shown.and_then(|a| self.agent_view(&block, &a)) {
                    t.focus.focus(window, cx);
                }
            }
        } else if pane_changed {
            // Outside an agent view, the agent shown later follows the focused pane.
            self.agent = None;
            // A mod pane takes the keyboard on a click; until then the window holds
            // it, so another tab's terminal can't keep it (and pull its tab back).
            if no_dialog {
                focused
                    .and_then(|p| self.pane_focus(&p, cx))
                    .unwrap_or_else(|| self.focus.clone())
                    .focus(window, cx);
            }
        } else if revealed {
            self.refocus_pane(window, cx);
        }
        self.share_seen(self.watched_addresses(), cx);
        self.publish_model(cx);
        self.save_layout_changes();
        cx.notify();
    }

    /// Key path for `terminal.copy`. Copies and clears when there is a selection.
    /// Returns whether it copied. False means the key should reach the program.
    pub(in crate::window) fn copy_key(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(t) = self.focused_terminal(window, cx) else {
            return true;
        };
        t.view.update(cx, |v, cx| {
            if !v.copy(cx) {
                return false;
            }
            v.clear_selection(cx);
            true
        })
    }

    pub(in crate::window) fn view_mod(&self, name: &str) -> Option<&Found> {
        self.folders.get(name).filter(|folder| folder.has_view)
    }
}
