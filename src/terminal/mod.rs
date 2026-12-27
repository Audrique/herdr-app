//! A pane showing one core terminal: bytes in from the core, frames drawn
//! with GPUI, keys and mouse encoded by libghostty-vt and sent back.

mod connection;
mod find;
mod graphics;
mod grid;
mod input;
pub(crate) mod links;
mod render;
#[cfg(test)]
mod tests;
pub(crate) mod vt;

pub(crate) use connection::output::flush_output_clock;
pub(crate) use connection::shown_title;
pub(crate) use grid::{grid_size, initial_display};
pub(crate) use input::scroll::scroll_target;
pub(crate) use render::fonts::cell_size;

use crate::core::Core;
use crate::terminal::grid::{DisplayFacts, device_cell};
use crate::terminal::input::selection::SelectionDrag;
use crate::terminal::links::interaction::LinkResolution;
use crate::terminal::render::rows::PaintedRows;
use crate::terminal::vt::{Rgb, Vt};
use gpui::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// The slot of a terminal shown in a pane in place of its own (`<pane>#swap`).
pub(crate) const SWAP: &str = "#swap";

pub fn hsla(c: Rgb) -> Hsla {
    Rgba {
        r: c.0 as f32 / 255.0,
        g: c.1 as f32 / 255.0,
        b: c.2 as f32 / 255.0,
        a: 1.0,
    }
    .into()
}

pub enum TerminalEvent {
    Clicked,
    Peek(String),
    Link(links::Click),
    TitleChanged,
    SelectionChanged,
    /// History scroll position changed enough for mods that watch `panes().scroll`.
    ScrollChanged,
    /// The program ended.
    Ended,
    /// Right-click where the program doesn't take the mouse: the pane menu.
    ContextMenu(Point<Pixels>),
    DropUnavailable(&'static str),
    TransferFailed {
        title: String,
        body: String,
    },
}

#[derive(Default)]
struct ProgramPadding {
    /// The chosen cell background, or no dominant color.
    choice: Option<Option<Rgb>>,
    background: Option<Rgb>,
}

/// What the canvas closures need, shared outside the entity so prepaint can resize.
struct Grid {
    padding: Option<ProgramPadding>,
    vt: Vt,
    fitted: (u16, u16),
    size_control: bool,
    leads: Option<bool>,
    core: Arc<Core>,
    channel: Option<u32>,
    attach_ready: bool,
    fit_ready: Option<async_channel::Sender<()>>,
    cell: Size<Pixels>,
    /// The window's scale factor, from the last prepaint. Programs see cells,
    /// images and pixel mouse reports in device pixels, as in Ghostty.
    scale: f32,
    /// The cell in device pixels the local screen was sized with.
    vt_cell: (u32, u32),
    /// The colors and device-pixel cell size the core was last told.
    told_display: Option<DisplayFacts>,
    /// Full terminal canvas before fitting a shared, smaller grid.
    viewport: Option<Bounds<Pixels>>,
    /// Top-left of the cell grid in window coordinates, from the last paint.
    origin: Point<Pixels>,
    buttons_down: Vec<MouseButton>,
    /// Kitty images uploaded for drawing, by (image, generation, source rect).
    images: HashMap<(u32, u64, [u32; 4]), Arc<RenderImage>>,
    /// Where the pointer is over the pane.
    hover: Option<Point<Pixels>>,
    /// The link under the pointer to underline: (row, first column, last column).
    link_spans: vt::Spans,
    /// Text an input method is still composing ("nihao" before "\u{4f60}\u{597d}"),
    /// drawn at the cursor; the program sees only the finished text.
    marked: Option<String>,
    /// The cursor's cell in window coordinates, from the last paint: where the
    /// input method puts its candidate window.
    cursor_at: Option<Bounds<Pixels>>,
    /// The scroll thumb's grabbable lane from the last paint, in window
    /// coordinates (wider than the few px drawn).
    thumb: Option<Bounds<Pixels>>,
    track: Option<Bounds<Pixels>>,
    painted: Option<PaintedRows>,
}

/// The window supplies one snapshot for the pane. Live controls such as the
/// keyboard can change between paints, before Core sends another listing.
#[derive(Default)]
pub struct PaneContext {
    pub cwd: Option<PathBuf>,
    pub link_handlers: Rc<RefCell<links::Handlers>>,
    pub keyboard: Rc<crate::keys::KeyboardMode>,
    pub terminals: Rc<crate::core::events::TerminalRecords>,
    pub right_click_to_program: bool,
}

pub struct TerminalView {
    pub address: String,
    pub title: String,
    pub ended: Option<String>,
    /// The core connection dropped; waiting to reattach.
    pub lost: bool,
    selection_drag: Option<SelectionDrag>,
    published_selection: Option<vt::SelectionPositions>,
    /// A scroll thumb drag is: the px into the thumb it was grabbed at.
    scrollbar_grab: Option<f32>,
    pub pane: PaneContext,
    link_resolution: LinkResolution,
    /// Files on their way to this terminal's machine for over a second: what
    /// the pane says meanwhile, by send.
    sending: Vec<(u64, &'static str)>,
    grid: Rc<RefCell<Grid>>,
    focus: FocusHandle,
    last_focus: Option<bool>,
    pending_focus: bool,
    /// The window frame this terminal was last put on screen in (`FRAME`).
    shown_in: Cell<u64>,
    /// When the person last typed or sent an active pointer event here.
    typed_at: Cell<Option<Instant>>,
    /// Scrolled this gesture, in lines, toward the next whole one.
    scrolled: Point<f32>,
    find: find::FindBar,
    attach_deadline: Instant,
    /// Last observed distance; output only publishes transitions to/from the end.
    published_from_bottom: Option<u64>,
    _render_hold: Option<(Instant, Task<()>)>,
    _reader: Option<Task<()>>,
}

/// The window's frame number, counted where the window renders.
static FRAME: AtomicU64 = AtomicU64::new(0);

pub fn next_frame() {
    FRAME.fetch_add(1, Ordering::Relaxed);
}

impl EventEmitter<TerminalEvent> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TerminalView {
    /// Attached tabs follow the window's theme even when they are not drawn.
    pub fn refresh_theme(&self) {
        let mut g = self.grid.borrow_mut();
        let cell = device_cell(g.cell, g.scale);
        g.refresh_theme(&vt::theme(), cell, None);
    }

    /// Its title as shown (see `shown_title`); news only when that changed.
    fn set_title(&mut self, title: &str, cx: &mut Context<Self>) {
        let shown = shown_title(title);
        if shown != self.title {
            self.title = shown.into_owned();
            cx.emit(TerminalEvent::TitleChanged);
        }
    }

    #[cfg(test)]
    pub(crate) fn dimensions(&self) -> (u16, u16) {
        let grid = self.grid.borrow();
        (grid.vt.cols, grid.vt.rows)
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// The focused terminal remains the action target while its local find
    /// input owns keyboard focus (notably for search, copy and paste commands).
    pub fn owns_keyboard_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.is_focused(window) || self.find_field_focused(window, cx)
    }

    /// The same terminal can appear in its pane and in a peek. Commands
    /// and mod reads should agree on which view the person is using.
    pub(crate) fn display_priority(
        &self,
        window: &Window,
        cx: &App,
        in_own_pane: bool,
    ) -> (bool, bool, bool) {
        (
            self.owns_keyboard_focus(window, cx),
            self.on_screen_this_frame(),
            in_own_pane,
        )
    }

    /// The window puts this terminal on screen in the frame it's building.
    pub fn mark_shown(&self) {
        self.shown_in.set(FRAME.load(Ordering::Relaxed));
    }

    /// A hidden pane cannot render its focus loss.
    pub fn blur(&mut self) {
        self.report_focus(false);
    }

    fn report_focus(&mut self, focused: bool) {
        let previous = self.last_focus.replace(focused);
        if previous.unwrap_or(false) == focused {
            return;
        }
        let grid = self.grid.borrow();
        // Restoring focus on the first frame must not claim a shared terminal's size.
        if previous.is_none() && grid.size_control {
            return;
        }
        if let Some(channel) = grid.channel {
            grid.core.focus(channel, focused);
        } else {
            self.pending_focus = focused;
        }
    }

    /// Sizes a terminal that isn't on screen as its pane would be (`AppWindow::fit_hidden_tabs`).
    pub fn fit(&self, cols: u16, rows: u16, cell: Size<Pixels>, scale: f32) {
        self.grid.borrow_mut().fit(cols, rows, cell, scale);
    }

    pub fn on_screen_this_frame(&self) -> bool {
        self.shown_in.get() == FRAME.load(Ordering::Relaxed)
    }

    pub(crate) fn viewport(&self) -> Option<Bounds<Pixels>> {
        self.on_screen_this_frame()
            .then(|| self.grid.borrow().viewport)
            .flatten()
    }

    pub fn text_rows(&self, from: u64, count: u64) -> vt::TextRows {
        self.grid.borrow().vt.text_rows(from, count)
    }
}
