use crate::terminal::input::pointer::{mouse_at, scroll_delta_steps, scroll_mouse_bytes};
use crate::terminal::{TerminalEvent, TerminalView};
use ghostty_sys::*;
use gpui::*;
use serde_json::{Value, json};

/// Rows of scrollback history as Ghostty's scrollbar reports them. `from_bottom`
/// is 0 when the viewport is at (or past) the end; absent on the alternate screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollMetrics {
    pub total: u64,
    pub offset: u64,
    pub len: u64,
    pub from_bottom: u64,
}

impl ScrollMetrics {
    pub fn json(self) -> Value {
        json!({
            "total": self.total,
            "offset": self.offset,
            "len": self.len,
            "from_bottom": self.from_bottom,
        })
    }
}

pub(in crate::terminal) fn scroll_state_changed(
    previous: Option<u64>,
    current: Option<u64>,
) -> bool {
    previous.map(|n| n > 0) != current.map(|n| n > 0)
}

#[derive(Debug, PartialEq)]
pub enum ScrollTarget {
    Lines(isize),
    Pages(f64),
    Top,
    Bottom,
}

pub fn scroll_target(args: &Value) -> Result<ScrollTarget, String> {
    let given: Vec<&str> = ["lines", "pages", "to"]
        .into_iter()
        .filter(|key| is_given(args, key))
        .collect();
    match given.as_slice() {
        [] => Err("terminal.scroll needs one of lines, pages, to".into()),
        ["lines"] => whole_lines_arg(args).map(ScrollTarget::Lines),
        ["pages"] => pages_arg(args).map(ScrollTarget::Pages),
        ["to"] => edge_arg(args),
        _ => Err(format!(
            "terminal.scroll takes one of lines, pages, to, not {}",
            given.join(" and ")
        )),
    }
}

fn is_given(args: &Value, key: &str) -> bool {
    args.get(key).is_some_and(|value| !value.is_null())
}

fn whole_lines_arg(args: &Value) -> Result<isize, String> {
    let value = &args["lines"];
    value
        .as_i64()
        .and_then(|lines| isize::try_from(lines).ok())
        .ok_or_else(|| format!("terminal.scroll lines is not a whole number: {value}"))
}

fn pages_arg(args: &Value) -> Result<f64, String> {
    let value = &args["pages"];
    value
        .as_f64()
        .filter(|pages| pages.is_finite())
        .ok_or_else(|| format!("terminal.scroll pages is not a finite number: {value}"))
}

fn edge_arg(args: &Value) -> Result<ScrollTarget, String> {
    let value = &args["to"];
    match value.as_str() {
        Some("top") => Ok(ScrollTarget::Top),
        Some("bottom") => Ok(ScrollTarget::Bottom),
        _ => Err(format!(
            "terminal.scroll to is \"top\" or \"bottom\", not {value}"
        )),
    }
}

pub(in crate::terminal) fn pages_to_lines(pages: f64, rows: u16) -> isize {
    (pages * f64::from(rows)).round() as isize
}

/// A scroll thumb's top and length in px inside a `track` px lane: the
/// scrollable area is `total` rows, the `len`-row viewport sits `offset` rows
/// from its top. None when nothing scrolls; `min` keeps a huge scrollback
/// grabbable. The proportions are Herdr's scrollbar's.
pub(in crate::terminal) fn scrollbar_thumb(
    total: u64,
    offset: u64,
    len: u64,
    track: f32,
    min: f32,
) -> Option<(f32, f32)> {
    if total <= len || len == 0 || track <= 0.0 {
        return None;
    }
    let thumb = (track * len as f32 / total as f32).clamp(min.min(track), track);
    let travel = track - thumb;
    let top = if travel <= 0.0 {
        0.0
    } else {
        offset.min(total - len) as f32 / (total - len) as f32 * travel
    };
    Some((top, thumb))
}

// Use existing padding when possible, otherwise overlay the last few pixels.
// Scrollback appearing must not resize the terminal or reflow its output.
pub(in crate::terminal) fn scrollbar_lane(
    bounds: Bounds<Pixels>,
    origin: Point<Pixels>,
    text_width: Pixels,
    height: Pixels,
) -> Bounds<Pixels> {
    let edge = bounds.origin.x + bounds.size.width;
    let left = (origin.x + text_width)
        .min(edge - px(8.0))
        .max(bounds.origin.x);
    Bounds::new(point(left, origin.y), size(edge - left, height))
}

pub(in crate::terminal) fn scrollbar_grab_at(top: f32, len: f32, y: f32) -> f32 {
    if y >= top && y < top + len {
        y - top
    } else {
        len / 2.0
    }
}

/// The scroll position a thumb dragged to `top` px lands on, as a row offset
/// from the scrollback's top (`Vt::scroll_to_row`'s).
pub(in crate::terminal) fn scrollbar_row_at(
    total: u64,
    len: u64,
    track: f32,
    min: f32,
    top: f32,
) -> usize {
    let Some((_, thumb)) = scrollbar_thumb(total, 0, len, track, min) else {
        return 0;
    };
    let travel = track - thumb;
    if travel <= 0.0 {
        return 0;
    }
    (top.clamp(0.0, travel) / travel * (total - len) as f32).round() as usize
}

impl TerminalView {
    pub(in crate::terminal) fn scroll(
        &mut self,
        ev: &ScrollEvent,
        _w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        let mut g = self.grid.borrow_mut();
        let steps = scroll_delta_steps(
            &mut self.scrolled,
            ev.delta,
            ev.touch_phase,
            g.cell,
            g.vt.cols,
            g.vt.rows,
            crate::workspace::settings::get().terminal_scroll_speed,
        );
        let n = steps.y.unsigned_abs() as usize;
        if steps.x == 0 && n == 0 {
            return;
        }
        let up = steps.y > 0;
        if g.vt.mouse_tracking() {
            let pointer = mouse_at(&g, ev.position);
            let out = scroll_mouse_bytes(&mut g.vt, steps, ev.modifiers, pointer);
            self.send_pointer_input(&g, &out, true);
        } else if n == 0 {
            return;
        } else if g.vt.alt_screen() {
            let key = if up {
                GHOSTTY_KEY_ARROW_UP
            } else {
                GHOSTTY_KEY_ARROW_DOWN
            };
            let mut out = Vec::new();
            for _ in 0..n {
                out.extend(g.vt.encode_key(key, 0, 0, None, None));
            }
            self.send_pointer_input(&g, &out, true);
        } else {
            g.vt.scroll_viewport(if up { -(n as isize) } else { n as isize });
        }
        drop(g);
        self.publish_scroll_if_changed(cx);
        cx.notify();
    }

    pub fn scroll_history(&mut self, target: ScrollTarget, cx: &mut Context<Self>) {
        let mut g = self.grid.borrow_mut();
        let rows = g.vt.rows;

        match target {
            ScrollTarget::Lines(lines) => g.vt.scroll_viewport(lines),
            ScrollTarget::Pages(pages) => g.vt.scroll_viewport(pages_to_lines(pages, rows)),
            ScrollTarget::Top => g.vt.scroll_to_top(),
            ScrollTarget::Bottom => g.vt.scroll_to_bottom(),
        }
        drop(g);
        self.publish_scroll_if_changed(cx);
        cx.notify();
    }

    /// History scroll metrics for mods (`panes().scroll`). None on the alternate screen.
    pub fn scroll_metrics(&self) -> Option<ScrollMetrics> {
        let g = self.grid.borrow();
        if g.vt.alt_screen() {
            return None;
        }
        let sb = g.vt.scrollbar();
        let from_bottom = sb.total.saturating_sub(sb.offset.saturating_add(sb.len));
        Some(ScrollMetrics {
            total: sb.total,
            offset: sb.offset,
            len: sb.len,
            from_bottom,
        })
    }

    pub(in crate::terminal) fn publish_scroll_if_changed(&mut self, cx: &mut Context<Self>) {
        let from_bottom = self.scroll_metrics().map(|m| m.from_bottom);
        let previous = self.published_from_bottom;
        self.published_from_bottom = from_bottom;
        if scroll_state_changed(previous, from_bottom) {
            cx.emit(TerminalEvent::ScrollChanged);
        }
    }
}
