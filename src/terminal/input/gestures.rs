use super::pointer::link_mods;
use super::scroll::{scrollbar_grab_at, scrollbar_row_at};
use crate::terminal::{TerminalEvent, TerminalView};
use ghostty_sys::{
    GHOSTTY_MOUSE_ACTION_MOTION, GHOSTTY_MOUSE_ACTION_PRESS, GHOSTTY_MOUSE_ACTION_RELEASE,
};
use gpui::*;

impl TerminalView {
    pub(in crate::terminal) fn left_press(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(window, cx);
        if self.pane.keyboard.navigating() {
            cx.emit(TerminalEvent::Clicked);
        }
        self.grid.borrow().request_fit();
        cx.notify();
        if link_mods(&ev.modifiers) && self.click_link(ev.position, cx) {
            return;
        }

        if self.grab_scrollbar(ev.position, cx) {
            return;
        }
        if self.mouse(
            GHOSTTY_MOUSE_ACTION_PRESS,
            Some(ev.button),
            ev.position,
            ev.modifiers,
        ) {
            // The program took the click: Herdr's old selection ends, so a copy can't repeat it.
            self.clear_selection(cx);
        } else {
            self.start_selection(ev.position, ev.modifiers.shift && ev.click_count <= 1, cx);
        }
    }

    fn grab_scrollbar(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let mut g = self.grid.borrow_mut();
        if let (Some(track), Some(thumb)) = (g.track, g.thumb)
            && track.contains(&position)
        {
            let grab = scrollbar_grab_at(
                f32::from(thumb.origin.y),
                f32::from(thumb.size.height),
                f32::from(position.y),
            );
            self.scrollbar_grab = Some(grab);
            if !thumb.contains(&position) {
                let sb = g.vt.scrollbar();
                let top = f32::from(position.y - track.origin.y) - grab;
                let min = f32::from(g.cell.height);
                g.vt.scroll_to_row(scrollbar_row_at(
                    sb.total,
                    sb.len,
                    f32::from(track.size.height),
                    min,
                    top,
                ));
            }
            drop(g);
            self.publish_scroll_if_changed(cx);
            cx.notify();
            cx.stop_propagation();
            return true;
        }

        false
    }

    pub(in crate::terminal) fn right_press(
        &mut self,
        ev: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        if self.pane.right_click_to_program && self.takes_mouse(ev.modifiers) {
            self.mouse(
                GHOSTTY_MOUSE_ACTION_PRESS,
                Some(ev.button),
                ev.position,
                ev.modifiers,
            );
        } else {
            cx.emit(TerminalEvent::ContextMenu(ev.position));
        }
    }

    pub(in crate::terminal) fn middle_press(
        &mut self,
        ev: &MouseDownEvent,
        _: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        if !self.mouse(
            GHOSTTY_MOUSE_ACTION_PRESS,
            Some(ev.button),
            ev.position,
            ev.modifiers,
        ) {
            // macOS has no PRIMARY selection, so an unclaimed middle-click does nothing.
            #[cfg(target_os = "linux")]
            if let Some(text) = _cx
                .read_from_primary()
                .and_then(|item| item.text())
                .filter(|text| !text.is_empty())
            {
                let bytes = self.grid.borrow().vt.paste_bytes(&text);
                self.send(&bytes);
            }
            #[cfg(target_os = "windows")]
            self.paste(_cx);
        }
    }
    pub(in crate::terminal) fn hover_changed(
        &mut self,
        hovered: &bool,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !hovered {
            self.pointer_left_link(cx);
        }
    }
    pub(in crate::terminal) fn pointer_moved(
        &mut self,
        ev: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.grid.borrow_mut().hover = Some(ev.position);
        if link_mods(&ev.modifiers) || self.tracking_link() {
            cx.notify();
        }
        if self.selection_drag.is_none() && ev.pressed_button.is_none() {
            self.mouse(GHOSTTY_MOUSE_ACTION_MOTION, None, ev.position, ev.modifiers);
        }
    }

    // Capture outside the pane until the button that started the gesture is released.
    pub(in crate::terminal) fn capture_drag(view: WeakEntity<Self>, window: &mut Window) {
        let drag = view.clone();
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                let _ = drag.update(cx, |this, cx| this.drag_pointer(ev, cx));
            }
        });
        window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                let _ = view.update(cx, |this, cx| this.release_pointer(ev, cx));
            }
        });
    }

    fn drag_pointer(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        if let Some(grab) = self.scrollbar_grab {
            if ev.pressed_button != Some(MouseButton::Left) {
                self.scrollbar_grab = None;
                return;
            }
            let mut g = self.grid.borrow_mut();
            let sb = g.vt.scrollbar();
            let (track, min) = (
                f32::from(g.cell.height) * f32::from(g.vt.rows),
                f32::from(g.cell.height),
            );
            let top = f32::from(ev.position.y - g.origin.y) - grab;
            g.vt.scroll_to_row(scrollbar_row_at(sb.total, sb.len, track, min, top));
            drop(g);
            self.publish_scroll_if_changed(cx);
            cx.notify();
            return;
        }

        if self.selection_drag.is_some() {
            self.drag_selection(ev, cx);
        } else if ev.pressed_button.is_some() && !self.grid.borrow().buttons_down.is_empty() {
            self.mouse(
                GHOSTTY_MOUSE_ACTION_MOTION,
                ev.pressed_button,
                ev.position,
                ev.modifiers,
            );
        }
    }
    fn release_pointer(&mut self, ev: &MouseUpEvent, cx: &mut Context<Self>) {
        if self.scrollbar_grab.is_some() {
            if ev.button == MouseButton::Left {
                self.scrollbar_grab = None;
                cx.stop_propagation();
            }
            return;
        }
        if (self.selection_drag.is_none() || ev.button != MouseButton::Left)
            && self.grid.borrow().buttons_down.contains(&ev.button)
        {
            self.mouse(
                GHOSTTY_MOUSE_ACTION_RELEASE,
                Some(ev.button),
                ev.position,
                ev.modifiers,
            );
        }
        if self.selection_drag.is_some() && ev.button == MouseButton::Left {
            self.finish_selection(Some(ev.position), cx);
            cx.stop_propagation();
        }
    }
}
