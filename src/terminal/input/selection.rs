use crate::terminal::input::pointer::local;
use crate::terminal::render::bidi::bidi_shift_x;
use crate::terminal::vt::Select;
use crate::terminal::{FRAME, TerminalEvent, TerminalView, vt};
use gpui::*;
use std::sync::atomic::Ordering;
use std::time::Duration;

pub(in crate::terminal) fn selection_scroll_lines(y: f32, cell_height: f32, rows: u16) -> isize {
    let height = cell_height * rows as f32;
    let outside = if y < 0.0 {
        y
    } else if y >= height {
        y - height + 1.0
    } else {
        return 0;
    };
    (outside / cell_height).abs().ceil().clamp(1.0, 5.0) as isize
        * if outside < 0.0 { -1 } else { 1 }
}

pub(in crate::terminal) struct SelectionDrag {
    pointer: Point<Pixels>,
    extending: bool,
    _scroll: Task<()>,
}

impl TerminalView {
    pub(in crate::terminal) fn drag_selection(
        &mut self,
        ev: &MouseMoveEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = &mut self.selection_drag else {
            return;
        };
        drag.pointer = ev.position;
        if ev.pressed_button == Some(MouseButton::Left) {
            self.select(Select::Drag, ev.position, cx);
        } else {
            self.finish_selection(Some(ev.position), cx);
        }
    }

    pub fn selection(&self) -> Option<vt::SelectionPositions> {
        self.grid.borrow().vt.selection_positions()
    }

    pub(in crate::terminal) fn selection_changed(&mut self, cx: &mut Context<Self>) {
        let selection = self.selection();
        if selection != self.published_selection {
            self.published_selection = selection;
            cx.emit(TerminalEvent::SelectionChanged);
        }
    }

    pub fn selection_command(
        &mut self,
        name: &str,
        args: &serde_json::Value,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let mut grid = self.grid.borrow_mut();
        match name {
            "terminal.select" => {
                let at = match args.get("at") {
                None => None,
                Some(value) if value.as_str() == Some("cursor") => None,
                Some(value) => Some(serde_json::from_value::<vt::CellPosition>(value.clone())
                    .map_err(|_| "terminal.select at is cursor or {row, col} with nonnegative whole numbers")?),
            };
                let mode = match args.get("mode") {
                    None => "cell",
                    Some(value) => value
                        .as_str()
                        .ok_or("terminal.select mode is cell, word or line")?,
                };
                let to = args
                    .get("to")
                    .map(|value| {
                        serde_json::from_value::<vt::CellPosition>(value.clone()).map_err(
                            |_| "terminal.select to is {row, col} with nonnegative whole numbers",
                        )
                    })
                    .transpose()?;
                grid.vt.select_at(at, to, mode)?;
            }
            "terminal.adjust_selection" => {
                let direction = args
                    .get("direction")
                    .and_then(serde_json::Value::as_str)
                    .ok_or("terminal.adjust_selection needs a direction")?;
                grid.vt.adjust_selection(direction)?;
            }
            "terminal.clear_selection" => grid.vt.clear_selection(),
            _ => unreachable!(),
        }
        drop(grid);
        self.selection_changed(cx);
        self.publish_scroll_if_changed(cx);
        self.copy_primary(cx);
        cx.notify();
        Ok(())
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.grid.borrow_mut().vt.select_all();
        self.selection_changed(cx);
        self.copy_primary(cx);
        cx.notify();
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.grid.borrow_mut().vt.clear_selection();
        self.selection_changed(cx);
        cx.notify();
    }

    /// Starts a mouse selection. With `extend` (a single Shift+click) and a selection on
    /// screen, the press moves that selection's end instead, as in Terminal.app.
    pub(in crate::terminal) fn start_selection(
        &mut self,
        pos: Point<Pixels>,
        extend: bool,
        cx: &mut Context<Self>,
    ) {
        let extending = extend && self.selection().is_some();
        if extending {
            // This press bypasses the normal gesture, so end its click sequence.
            self.grid.borrow_mut().vt.reset_selection_gesture();
        }
        let scroll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let keep = this
                    .update(cx, |this, cx| {
                        let Some(pointer) = this.selection_drag.as_ref().map(|drag| drag.pointer)
                        else {
                            return false;
                        };
                        if this.shown_in.get() != FRAME.load(Ordering::Relaxed) {
                            this.finish_selection(None, cx);
                            return false;
                        }
                        let mut g = this.grid.borrow_mut();
                        let y = f32::from(pointer.y - g.origin.y);
                        let lines = selection_scroll_lines(y, f32::from(g.cell.height), g.vt.rows);
                        if lines != 0 {
                            g.vt.scroll_viewport(lines);
                            drop(g);
                            this.select(Select::Drag, pointer, cx);
                            this.publish_scroll_if_changed(cx);
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        });
        self.selection_drag = Some(SelectionDrag {
            pointer: pos,
            extending,
            _scroll: scroll,
        });
        self.select(Select::Press, pos, cx);
    }

    pub(in crate::terminal) fn finish_selection(
        &mut self,
        pos: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        let mut g = self.grid.borrow_mut();
        g.buttons_down.retain(|b| *b != MouseButton::Left);
        if let Some(pos) = pos {
            drop(g);
            self.select(Select::Release, pos, cx);
        } else {
            g.vt.clear_selection();
            drop(g);
            self.selection_changed(cx);
            cx.notify();
        }
        self.selection_drag = None;
    }

    /// Selecting with the mouse (when the program doesn't take it).
    fn select(&mut self, step: Select, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let mut g = self.grid.borrow_mut();
        let (x, y) = local(&g, pos);
        let (cw, ch) = (f32::from(g.cell.width), f32::from(g.cell.height));
        let row = (y / ch) as u16;
        let height = ch * g.vt.rows as f32;
        // A right-to-left row shows its cells reordered: the pointer is over a visual
        // column, the selection wants the logical cell shown there. The row is read
        // from the screen now, as the autoscroll tick has just moved it.
        let x = if crate::workspace::settings::get().terminal_rtl
            && let Some(cells) = g.vt.viewport_row(row.min(g.vt.rows.saturating_sub(1)))
        {
            bidi_shift_x(&cells, x, cw, true)
        } else {
            x
        };
        let col = (x / cw) as u16;
        if self
            .selection_drag
            .as_ref()
            .is_some_and(|drag| drag.extending)
        {
            g.vt.extend_selection(col, row);
        } else {
            g.vt.select(step, (col, row), (x, y), cw, height);
        }
        drop(g);
        self.selection_changed(cx);
        if matches!(step, Select::Release) {
            if crate::workspace::settings::get().copy_on_select {
                // Copy on select, as in Herdr.
                self.copy(cx);
            } else {
                self.copy_primary(cx);
            }
        }
        cx.notify();
    }
}
