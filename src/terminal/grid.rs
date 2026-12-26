use crate::terminal::render::fonts::cell_size;
use crate::terminal::render::padding::padding_background;
use crate::terminal::vt::Rgb;
use crate::terminal::{Grid, ProgramPadding, TerminalView, vt};
use gpui::*;
use serde_json::json;

pub(in crate::terminal) fn pad() -> (f32, f32) {
    let p = crate::workspace::settings::get().terminal_padding;
    let zoom = crate::workspace::settings::zoom();
    (p[0] * zoom, p[1] * zoom)
}

pub(crate) fn grid_size(bounds: Size<Pixels>, cell: Size<Pixels>) -> (u16, u16) {
    let (px_, py_) = pad();
    let cols = ((f32::from(bounds.width) - 2.0 * px_) / f32::from(cell.width))
        .floor()
        .max(2.0) as u16;
    let rows = ((f32::from(bounds.height) - 2.0 * py_) / f32::from(cell.height))
        .floor()
        .max(1.0) as u16;
    (cols, rows)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::terminal) struct DisplayFacts {
    fg: Rgb,
    bg: Rgb,
    cursor: Rgb,
    /// In device pixels, what the core reports to programs (CSI 14t, 16t).
    cell: (u32, u32),
}

/// Only send changed facts; a theme switch need not change the cell size.
pub(in crate::terminal) fn display_update(
    told: &mut Option<DisplayFacts>,
    theme: &vt::Theme,
    cell: (u32, u32),
) -> Option<serde_json::Value> {
    let facts = DisplayFacts {
        fg: theme.fg,
        bg: theme.bg,
        cursor: theme.cursor,
        cell,
    };
    if *told == Some(facts) {
        return None;
    }
    *told = Some(facts);
    let hex = |c: Rgb| format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2);
    Some(
        json!({"fg": hex(facts.fg), "bg": hex(facts.bg), "cursor": hex(facts.cursor), "cell": [cell.0, cell.1]}),
    )
}

pub fn initial_display(window: &Window) -> serde_json::Value {
    display_update(
        &mut None,
        &vt::theme(),
        device_cell(cell_size(window), window.scale_factor()),
    )
    .unwrap()
}

impl Grid {
    pub(super) fn new(core: std::sync::Arc<crate::core::Core>, size_hint: (u16, u16)) -> Self {
        let (cols, rows) = (size_hint.0.max(2), size_hint.1.max(1));
        Self {
            padding: None,
            vt: vt::Vt::new(cols, rows),
            fitted: (cols, rows),
            size_control: core.supports_size_control(),
            leads: None,
            core,
            channel: None,
            attach_ready: false,
            fit_ready: None,
            cell: size(px(9.0), px(18.0)),
            scale: 1.0,
            vt_cell: (9, 18),
            told_display: None,
            viewport: None,
            origin: Point::default(),
            buttons_down: Vec::new(),
            images: Default::default(),
            hover: None,
            link_spans: Vec::new(),
            marked: None,
            cursor_at: None,
            thumb: None,
            track: None,
            painted: None,
        }
    }

    pub(in crate::terminal) fn ready_to_attach(&mut self) {
        self.attach_ready = true;
        if let Some(ready) = self.fit_ready.take() {
            let _ = ready.try_send(());
        }
    }

    pub(in crate::terminal) fn refresh_theme(
        &mut self,
        theme: &vt::Theme,
        cell: (u32, u32),
        preference: Option<(u16, u16)>,
    ) {
        self.vt.set_theme(theme.clone());
        if let Some(chan) = self.channel {
            let mut facts = display_update(&mut self.told_display, theme, cell);
            if let Some((cols, rows)) = preference {
                facts.get_or_insert_with(|| json!({}))["size"] =
                    json!({"cols": cols, "rows": rows});
            }
            if let Some(facts) = facts {
                self.core.facts(chan, &facts);
            }
        }
    }

    /// Resolve the color from the resized frame that this canvas will paint.
    pub(in crate::terminal) fn frame_for_padding(&mut self) -> Option<vt::Frame> {
        let padding = self.padding.as_mut()?;
        if padding.background.is_none() && !self.vt.might_render_alt() {
            return None;
        }
        let frame = self.vt.frame();
        padding.choice = frame
            .alt_screen
            .then(|| padding_background(&frame, padding.choice))
            .flatten();
        padding.background = match padding.choice {
            Some(Some(color)) => Some(color),
            Some(None)
                if frame.bg != vt::theme().bg
                    && crate::workspace::settings::get().terminal_opacity == 1. =>
            {
                Some(frame.bg)
            }
            _ => None,
        };
        Some(frame)
    }

    pub(in crate::terminal) fn fit(
        &mut self,
        cols: u16,
        rows: u16,
        cell: Size<Pixels>,
        scale: f32,
    ) {
        self.cell = cell;
        self.scale = scale;
        let changed = self.fitted != (cols, rows);
        self.fitted = (cols, rows);
        let dev = device_cell(cell, scale);
        self.refresh_theme(
            &vt::theme(),
            dev,
            (self.size_control && changed).then_some(self.fitted),
        );
        self.ready_to_attach();
        if self.size_control {
            if dev != self.vt_cell {
                self.vt.set_cell_size(dev.0, dev.1);
                self.vt_cell = dev;
            }
        } else if self.resize_vt(cols, rows) {
            self.request_fit();
            if let Some(ch) = self.channel {
                self.core.automatic_input(ch, &self.vt.take_replies());
            }
        }
    }

    pub(in crate::terminal) fn resize_vt(&mut self, cols: u16, rows: u16) -> bool {
        let dev = device_cell(self.cell, self.scale);
        if (cols, rows) == (self.vt.cols, self.vt.rows) && dev == self.vt_cell {
            return false;
        }
        self.vt_cell = dev;
        self.vt.resize(cols, rows, dev.0, dev.1);
        true
    }

    pub(in crate::terminal) fn show_fit(&self) -> bool {
        self.leads == Some(false) && (self.vt.cols, self.vt.rows) != self.fitted
    }

    pub(in crate::terminal) fn request_fit(&self) {
        if let Some(ch) = self.channel {
            let (cols, rows) = self.fitted;
            self.core.resize(ch, cols, rows);
        }
    }
}

/// A cell in device pixels.
pub(in crate::terminal) fn device_cell(cell: Size<Pixels>, scale: f32) -> (u32, u32) {
    let px = |v: Pixels| (f32::from(v) * scale).round().max(1.0) as u32;
    (px(cell.width), px(cell.height))
}

impl TerminalView {
    pub(crate) fn set_padding_extension(
        view: &Entity<Self>,
        extend: bool,
        cx: &mut App,
    ) -> Option<Rgb> {
        let (background, redraw) = {
            let mut grid = view.read(cx).grid.borrow_mut();
            let changed = grid.padding.is_some() != extend;
            if changed {
                grid.padding = extend.then(ProgramPadding::default);
            }
            let redraw = changed && grid.vt.rendered_alt_screen();
            (
                grid.padding.as_ref().and_then(|padding| padding.background),
                redraw,
            )
        };
        if redraw {
            let id = view.entity_id();
            cx.defer(move |cx| cx.notify(id));
        }
        background
    }

    pub(crate) fn program_background(&self) -> Option<Rgb> {
        self.grid
            .borrow()
            .padding
            .as_ref()
            .and_then(|padding| padding.background)
    }
}
