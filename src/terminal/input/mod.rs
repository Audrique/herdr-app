mod gestures;
pub(in crate::terminal) mod keyboard;
pub(in crate::terminal) mod pointer;
pub(in crate::terminal) mod scroll;
pub(in crate::terminal) mod selection;
pub(in crate::terminal) mod transfer;

use crate::terminal::{Grid, TerminalView};
use gpui::*;
use std::time::Instant;

/// OS text input (AltGr, Pinyin, Japanese, Korean, dead keys) types here.
/// Native composition previews reach this handler; other keys go through
/// `key_bytes`. The program gets the finished text as it is.
impl EntityInputHandler for TerminalView {
    fn accepts_text_input(&self, window: &mut Window, _cx: &mut Context<Self>) -> bool {
        self.focus.is_focused(window) && !crate::mods::whistle_normal()
    }

    fn text_for_range(
        &mut self,
        range: std::ops::Range<usize>,
        adjusted: &mut Option<std::ops::Range<usize>>,
        _w: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let marked = self.grid.borrow().marked.clone().unwrap_or_default();
        let units: Vec<u16> = marked.encode_utf16().collect();
        let range = range.start.min(units.len())..range.end.min(units.len());
        *adjusted = Some(range.clone());
        Some(String::from_utf16_lossy(&units[range]))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled: bool,
        _w: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let len = self
            .grid
            .borrow()
            .marked
            .as_ref()
            .map_or(0, |m| m.encode_utf16().count());
        Some(UTF16Selection {
            range: len..len,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _w: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<std::ops::Range<usize>> {
        self.grid
            .borrow()
            .marked
            .as_ref()
            .filter(|m| !m.is_empty())
            .map(|m| 0..m.encode_utf16().count())
    }

    fn unmark_text(&mut self, _w: &mut Window, cx: &mut Context<Self>) {
        self.grid.borrow_mut().marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _range: Option<std::ops::Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.grid.borrow_mut().marked = None;
        // A platform commit can arrive without a key event, using the old
        // frame's handler. Check the current focus and mode at admission.
        if self.focus.is_focused(window) && !crate::mods::whistle_normal() {
            self.send(text.as_bytes());
        }
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<std::ops::Range<usize>>,
        text: &str,
        _selected: Option<std::ops::Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.focus.is_focused(window) || crate::mods::whistle_normal() {
            return;
        }
        self.grid.borrow_mut().marked = (!text.is_empty()).then(|| text.to_owned());
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range: std::ops::Range<usize>,
        _element: Bounds<Pixels>,
        _w: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let g = self.grid.borrow();
        let at = g.cursor_at?;
        Some(Bounds::new(
            at.origin + point(g.cell.width * range.start as f32, px(0.0)),
            at.size,
        ))
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _w: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl TerminalView {
    pub(in crate::terminal) fn send(&self, bytes: &[u8]) {
        self.typed_at.set(Some(Instant::now()));
        let mut g = self.grid.borrow_mut();
        if let Some(ch) = g.channel
            && !bytes.is_empty()
        {
            g.vt.scroll_to_bottom();
            g.core.input(ch, bytes);
        }
    }

    pub(in crate::terminal) fn send_pointer_input(
        &self,
        g: &Grid,
        bytes: &[u8],
        interactive: bool,
    ) {
        if let Some(ch) = g.channel
            && !bytes.is_empty()
        {
            if interactive {
                self.typed_at.set(Some(Instant::now()));
            }
            g.core.input(ch, bytes);
        }
    }
}

impl TerminalView {
    pub(in crate::terminal) fn handle_action(
        &mut self,
        a: &herdr_shell::action::ShellAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let find_focused = self.find_field_focused(window, cx);
        if find_focused {
            if matches!(
                a.id(),
                "nix-whistle.mode:whistle" | "nix-whistle.switch-mode"
            ) && crate::mods::whistle_owner().is_some()
            {
                self.find.focus_controls(window, cx);
                cx.notify();
                return;
            }
            let action: Option<Box<dyn gpui::Action>> = match a.id() {
                "terminal.copy" => Some(Box::new(gpui_base::input::Copy)),
                "terminal.paste" | "terminal.paste_image" if self.find.controls_focused(window) => {
                    cx.stop_propagation();
                    return;
                }
                "terminal.paste" | "terminal.paste_image" => {
                    Some(Box::new(gpui_base::input::Paste))
                }
                _ => None,
            };
            if let Some(action) = action {
                window.dispatch_action(action, cx);
                cx.stop_propagation();
                return;
            }
        }
        // `send:<text>` bindings from keys.json type into this terminal.
        match a.id().strip_prefix("send:") {
            Some(_) if find_focused || crate::mods::whistle_normal() => cx.stop_propagation(),
            Some(text) => self.send(text.as_bytes()),
            None => cx.propagate(),
        }
    }
}
