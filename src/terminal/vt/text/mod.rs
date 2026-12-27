pub(super) mod links;

use crate::terminal::vt::Vt;
use crate::terminal::vt::screen::Cell;
use ghostty_sys::*;
use std::ffi::c_void;

pub(super) const MAX_TERMINAL_ROWS: u64 = 128;

pub struct TextRows {
    pub total: u64,
    pub rows: Vec<TextRow>,
}

pub struct TextRow {
    pub cells: Vec<TextCell>,
    pub wrapped: bool,
}

pub struct TextCell {
    pub text: String,
    pub wide: bool,
}

pub(super) fn row_wraps(reference: &GhosttyGridRef) -> bool {
    let mut row: GhosttyRow = Default::default();
    let mut wrapped = false;
    unsafe {
        ghostty_grid_ref_row(reference, &mut row) == GHOSTTY_SUCCESS
            && ghostty_row_get(
                row,
                GHOSTTY_ROW_DATA_WRAP,
                &mut wrapped as *mut _ as *mut c_void,
            ) == GHOSTTY_SUCCESS
            && wrapped
    }
}

pub(super) fn cell_grapheme(reference: &GhosttyGridRef) -> String {
    let mut stack = [0; 16];
    let mut len = 0;
    let result =
        unsafe { ghostty_grid_ref_graphemes(reference, stack.as_mut_ptr(), stack.len(), &mut len) };
    match result {
        GHOSTTY_SUCCESS => stack[..len]
            .iter()
            .filter_map(|&cp| char::from_u32(cp))
            .collect(),
        GHOSTTY_OUT_OF_SPACE => {
            let mut buffer = vec![0; len];
            let result = unsafe {
                ghostty_grid_ref_graphemes(reference, buffer.as_mut_ptr(), buffer.len(), &mut len)
            };
            if result != GHOSTTY_SUCCESS {
                return String::new();
            }
            buffer
                .into_iter()
                .take(len)
                .filter_map(char::from_u32)
                .collect()
        }
        _ => String::new(),
    }
}

impl Vt {
    /// The text and width of the cells of viewport row `row`, as the screen holds
    /// them now (not as last painted): enough to find where right-to-left text
    /// shows. A wide character's tail cell is empty.
    pub fn viewport_row(&self, row: u16) -> Option<Vec<Cell>> {
        if row >= self.rows {
            return None;
        }
        let mut r = self.grid_ref(GHOSTTY_POINT_TAG_VIEWPORT, 0, row as u32)?;
        let mut cells = Vec::with_capacity(self.cols as usize);
        for x in 0..self.cols {
            r.x = x;
            let mut cell = Cell::default();
            unsafe {
                let mut raw: GhosttyCell = Default::default();
                ghostty_grid_ref_cell(&r, &mut raw);
                let mut wide: GhosttyCellWide = GHOSTTY_CELL_WIDE_NARROW;
                ghostty_cell_get(
                    raw,
                    GHOSTTY_CELL_DATA_WIDE,
                    &mut wide as *mut _ as *mut c_void,
                );
                cell.wide = wide == GHOSTTY_CELL_WIDE_WIDE;
                if wide != GHOSTTY_CELL_WIDE_SPACER_TAIL && wide != GHOSTTY_CELL_WIDE_SPACER_HEAD {
                    let text = cell_grapheme(&r);
                    if !text.is_empty() && !text.starts_with('\u{10eeee}') {
                        let mut style = GhosttyStyle {
                            size: std::mem::size_of::<GhosttyStyle>(),
                            ..Default::default()
                        };
                        if ghostty_grid_ref_style(&r, &mut style) == GHOSTTY_SUCCESS
                            && !style.invisible
                        {
                            cell.text = text;
                        }
                    }
                }
            }
            cells.push(cell);
        }
        Some(cells)
    }

    pub fn text_rows(&self, from: u64, count: u64) -> TextRows {
        let total = self.scrollbar().total;
        let end = total.min(from.saturating_add(count.min(MAX_TERMINAL_ROWS)));
        let rows = (from..end)
            .map_while(|y| self.text_row(u32::try_from(y).ok()?))
            .collect();
        TextRows { total, rows }
    }

    fn text_row(&self, y: u32) -> Option<TextRow> {
        let mut reference = self.grid_ref(GHOSTTY_POINT_TAG_SCREEN, 0, y)?;
        let wrapped = row_wraps(&reference);
        let mut cells = Vec::with_capacity(self.cols as usize);
        for x in 0..self.cols {
            reference.x = x;
            let mut cell: GhosttyCell = Default::default();
            let mut width = GHOSTTY_CELL_WIDE_NARROW;
            unsafe {
                ghostty_grid_ref_cell(&reference, &mut cell);
                ghostty_cell_get(
                    cell,
                    GHOSTTY_CELL_DATA_WIDE,
                    &mut width as *mut _ as *mut c_void,
                );
            }
            if matches!(
                width,
                GHOSTTY_CELL_WIDE_SPACER_HEAD | GHOSTTY_CELL_WIDE_SPACER_TAIL
            ) {
                continue;
            }
            cells.push(TextCell {
                text: cell_grapheme(&reference),
                wide: width == GHOSTTY_CELL_WIDE_WIDE,
            });
        }
        Some(TextRow { cells, wrapped })
    }
}
