use crate::terminal::render::bidi::bidi_shift_x;
use crate::terminal::vt::Vt;
use crate::terminal::{Grid, TerminalView, vt};
use ghostty_sys::*;
use gpui::*;

// Held-button events belong to the pane that received the press.
pub(in crate::terminal) fn track_mouse_button(
    buttons: &mut Vec<MouseButton>,
    action: GhosttyMouseAction,
    button: Option<MouseButton>,
) -> bool {
    if let Some(button) = button {
        if action == GHOSTTY_MOUSE_ACTION_PRESS {
            if !buttons.contains(&button) {
                buttons.push(button);
            }
        } else if !buttons.contains(&button) {
            return false;
        } else if action == GHOSTTY_MOUSE_ACTION_RELEASE {
            buttons.retain(|b| *b != button);
        }
    }
    true
}

pub(in crate::terminal) fn mouse_mods(m: Modifiers) -> GhosttyMods {
    let mut mods = 0;
    if m.shift {
        mods |= GHOSTTY_MODS_SHIFT as GhosttyMods;
    }
    if m.alt {
        mods |= GHOSTTY_MODS_ALT as GhosttyMods;
    }
    if m.control {
        mods |= GHOSTTY_MODS_CTRL as GhosttyMods;
    }
    mods
}

pub(in crate::terminal) fn link_mods(m: &Modifiers) -> bool {
    let key = if cfg!(target_os = "macos") {
        m.platform && !m.control
    } else {
        m.control && !m.platform
    };
    key && !m.alt && !m.shift
}

pub(in crate::terminal) fn local(g: &Grid, p: Point<Pixels>) -> (f32, f32) {
    (
        f32::from(p.x - g.origin.x).max(0.0),
        f32::from(p.y - g.origin.y).max(0.0),
    )
}

pub(in crate::terminal) fn scroll_delta_steps(
    scrolled: &mut Point<f32>,
    delta: ScrollDelta,
    phase: TouchPhase,
    cell: Size<Pixels>,
    cols: u16,
    rows: u16,
    speed: f32,
) -> Point<i32> {
    let lines = match delta {
        // As in Ghostty, a sideways notch moves one column; a vertical one, three lines.
        ScrollDelta::Lines(p) if cfg!(target_os = "macos") => {
            if speed == 1.0 {
                return point(macos_wheel_steps(p.x) / 3, macos_wheel_steps(p.y));
            }
            let y = if p.y == 0.0 {
                0.0
            } else {
                p.y.signum() * p.y.abs().max(1.0) * 3.0 * speed
            };
            return point(
                macos_wheel_steps(p.x) / 3,
                scroll_steps(&mut scrolled.y, phase, y, rows as f32),
            );
        }
        ScrollDelta::Lines(p) => p,
        ScrollDelta::Pixels(p) => point(p.x / cell.width, p.y / cell.height),
    };
    point(
        scroll_steps(&mut scrolled.x, phase, lines.x, cols as f32),
        scroll_steps(&mut scrolled.y, phase, lines.y * speed, rows as f32),
    )
}

pub(in crate::terminal) fn scroll_mouse_bytes(
    vt: &mut Vt,
    steps: Point<i32>,
    mods: Modifiers,
    pointer: vt::MousePoint,
) -> Vec<u8> {
    let mut out = Vec::new();
    for (steps, positive, negative) in [
        (
            steps.y,
            GHOSTTY_MOUSE_BUTTON_FOUR,
            GHOSTTY_MOUSE_BUTTON_FIVE,
        ),
        (
            steps.x,
            GHOSTTY_MOUSE_BUTTON_SIX,
            GHOSTTY_MOUSE_BUTTON_SEVEN,
        ),
    ] {
        let button = if steps > 0 { positive } else { negative };
        for _ in 0..steps.unsigned_abs() {
            out.extend(vt.encode_mouse(
                GHOSTTY_MOUSE_ACTION_PRESS,
                Some(button),
                mouse_mods(mods),
                pointer,
                false,
            ));
        }
    }
    out
}

/// Whole lines to scroll for one scroll event. A touchpad sends many small
/// moves: they add up to a line before one scrolls (as in Zed), and each
/// gesture starts from nothing. Kept under a screen, so turning back is quick.
pub(in crate::terminal) fn scroll_steps(
    scrolled: &mut f32,
    phase: TouchPhase,
    lines: f32,
    rows: f32,
) -> i32 {
    match phase {
        TouchPhase::Started => {
            *scrolled = 0.0;
            0
        }
        TouchPhase::Moved => {
            let before = scrolled.trunc() as i32;
            *scrolled += lines;
            let after = scrolled.trunc() as i32;
            *scrolled %= rows.max(1.0);
            after - before
        }
        _ => 0,
    }
}

/// Lines for a macOS mouse wheel event, as Ghostty scrolls them. macOS reports
/// wheel ticks, a slow notch as a fraction of one (often 0.1), so an event counts
/// as at least one tick, times Ghostty's default wheel multiplier of 3, with the
/// fraction dropped.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(in crate::terminal) fn macos_wheel_steps(ticks: f32) -> i32 {
    if ticks == 0.0 {
        return 0;
    }
    (ticks.signum() * ticks.abs().max(1.0) * 3.0).trunc() as i32
}

/// A pointer position and the grid for mouse reports, in device pixels
/// (SGR-pixels mode reports pixels, as in Ghostty).
pub(in crate::terminal) fn mouse_at(g: &Grid, p: Point<Pixels>) -> vt::MousePoint {
    let ((x, y), scale) = (local(g, p), g.scale);
    vt::MousePoint::new(
        x * scale,
        y * scale,
        (
            f32::from(g.cell.width) * scale,
            f32::from(g.cell.height) * scale,
        ),
    )
}

impl TerminalView {
    /// The program tracks the mouse and Shift isn't held (Shift keeps the mouse Herdr's).
    pub(in crate::terminal) fn takes_mouse(&self, mods: Modifiers) -> bool {
        self.grid.borrow().vt.mouse_tracking() && !mods.shift
    }

    /// Sends a mouse event to a program that tracks the mouse. Returns whether it did
    /// (shift keeps the mouse for Herdr: selecting, the menu).
    pub(in crate::terminal) fn mouse(
        &mut self,
        action: GhosttyMouseAction,
        button: Option<MouseButton>,
        pos: Point<Pixels>,
        mods: Modifiers,
    ) -> bool {
        let mut g = self.grid.borrow_mut();
        if !track_mouse_button(&mut g.buttons_down, action, button) {
            return false;
        }
        if !g.vt.mouse_tracking() || mods.shift {
            return false;
        }
        let b = button.map(|b| match b {
            MouseButton::Left => GHOSTTY_MOUSE_BUTTON_LEFT,
            MouseButton::Right => GHOSTTY_MOUSE_BUTTON_RIGHT,
            MouseButton::Middle => GHOSTTY_MOUSE_BUTTON_MIDDLE,
            _ => GHOSTTY_MOUSE_BUTTON_UNKNOWN,
        });
        let mut pointer = mouse_at(&g, pos);
        // The program reports cells as it laid them out, not as they show reordered.
        if crate::workspace::settings::get().terminal_rtl
            && let Some(cells) = g.vt.viewport_row((pointer.y / pointer.cell_height) as u16)
        {
            pointer.x = bidi_shift_x(&cells, pointer.x, pointer.cell_width, false);
        }
        let any = !g.buttons_down.is_empty();
        let bytes = g.vt.encode_mouse(action, b, mouse_mods(mods), pointer, any);
        // Unpressed pointer motion keeps the normal output pacing.
        self.send_pointer_input(
            &g,
            &bytes,
            action != GHOSTTY_MOUSE_ACTION_MOTION || button.is_some(),
        );
        true
    }

    /// The pointer is over the pane: pressing or letting go of the link key redraws it.
    pub fn hovered(&self) -> bool {
        self.grid.borrow().hover.is_some()
    }
}
