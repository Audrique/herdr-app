use crate::terminal::vt::Vt;
use crate::terminal::vt::images::Placement;
use ghostty_sys::*;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct KittyVirtualPlacementSpec {
    pub(super) image_id: u32,
    pub(super) placement_id: u32,
    pub(super) columns: u32,
    pub(super) rows: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KittyVirtualCell {
    x: u16,
    y: u16,
    image_id_low: u32,
    image_id_high: Option<u32>,
    placement_id: u32,
    row: Option<u32>,
    col: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KittyVirtualRun {
    x: u16,
    y: u16,
    image_id_low: u32,
    image_id_high: Option<u32>,
    placement_id: u32,
    row: u32,
    col: u32,
    width: u32,
}

static KITTY_PLACEHOLDER_DIACRITICS: OnceLock<HashMap<u32, u32>> = OnceLock::new();

fn kitty_virtual_cell(x: u16, y: u16, grid_ref: &GhosttyGridRef) -> Option<KittyVirtualCell> {
    let mut graphemes = vec![0u32; 4];
    let mut len = 0;
    let mut style = GhosttyStyle {
        size: std::mem::size_of::<GhosttyStyle>(),
        ..Default::default()
    };
    unsafe {
        let result =
            ghostty_grid_ref_graphemes(grid_ref, graphemes.as_mut_ptr(), graphemes.len(), &mut len);
        if result == GHOSTTY_OUT_OF_SPACE {
            graphemes.resize(len, 0);
            if ghostty_grid_ref_graphemes(
                grid_ref,
                graphemes.as_mut_ptr(),
                graphemes.len(),
                &mut len,
            ) != GHOSTTY_SUCCESS
            {
                return None;
            }
        } else if result != GHOSTTY_SUCCESS {
            return None;
        }
        if len == 0 || graphemes[0] != 0x10eeee {
            return None;
        }
        if ghostty_grid_ref_style(grid_ref, &mut style) != GHOSTTY_SUCCESS {
            return None;
        }
    }
    graphemes.truncate(len);
    Some(KittyVirtualCell {
        x,
        y,
        image_id_low: kitty_placeholder_color_to_id(style.fg_color),
        image_id_high: graphemes
            .get(3)
            .and_then(|c| kitty_placeholder_diacritic_index(*c))
            .filter(|high| *high <= 255),
        placement_id: kitty_placeholder_color_to_id(style.underline_color),
        row: graphemes
            .get(1)
            .and_then(|c| kitty_placeholder_diacritic_index(*c)),
        col: graphemes
            .get(2)
            .and_then(|c| kitty_placeholder_diacritic_index(*c)),
    })
}

fn kitty_placeholder_color_to_id(color: GhosttyStyleColor) -> u32 {
    unsafe {
        match color.tag {
            GHOSTTY_STYLE_COLOR_PALETTE => u32::from(color.value.palette),
            GHOSTTY_STYLE_COLOR_RGB => {
                let rgb = color.value.rgb;
                (u32::from(rgb.r) << 16) | (u32::from(rgb.g) << 8) | u32::from(rgb.b)
            }
            _ => 0,
        }
    }
}

fn kitty_virtual_placement_geometry(
    run: KittyVirtualRun,
    spec: KittyVirtualPlacementSpec,
    image_width: u32,
    image_height: u32,
    cell_width: u32,
    cell_height: u32,
    generation: u64,
) -> Option<Placement> {
    if image_width == 0 || image_height == 0 {
        return None;
    }
    let cols = if spec.columns == 0 {
        image_width.div_ceil(cell_width)
    } else {
        spec.columns
    };
    let rows = if spec.rows == 0 {
        image_height.div_ceil(cell_height)
    } else {
        spec.rows
    };
    if run.col >= cols || run.row >= rows {
        return None;
    }
    let (grid_width, grid_height) = (
        f64::from(cols) * f64::from(cell_width),
        f64::from(rows) * f64::from(cell_height),
    );
    let scale = (grid_width / f64::from(image_width)).min(grid_height / f64::from(image_height));
    let (image_left, image_top) = (
        (grid_width - f64::from(image_width) * scale) / 2.0,
        (grid_height - f64::from(image_height) * scale) / 2.0,
    );
    let (left, top) = (
        f64::from(run.col) * f64::from(cell_width),
        f64::from(run.row) * f64::from(cell_height),
    );
    let (right, bottom) = (
        f64::from((run.col + run.width).min(cols)) * f64::from(cell_width),
        top + f64::from(cell_height),
    );
    let (x0, y0) = (left.max(image_left), top.max(image_top));
    let (x1, y1) = (
        right.min(image_left + f64::from(image_width) * scale),
        bottom.min(image_top + f64::from(image_height) * scale),
    );
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let sx0 = (((x0 - image_left) / scale).round() as u32).min(image_width - 1);
    let sy0 = (((y0 - image_top) / scale).round() as u32).min(image_height - 1);
    let sx1 = (((x1 - image_left) / scale).round() as u32).clamp(sx0 + 1, image_width);
    let sy1 = (((y1 - image_top) / scale).round() as u32).clamp(sy0 + 1, image_height);
    // Round shared edges, not slice lengths, so neighboring runs meet exactly.
    let width = (x1.round() - x0.round()) as u32;
    let height = (y1.round() - y0.round()) as u32;
    if width == 0 || height == 0 {
        return None;
    }
    Some(Placement {
        image: spec.image_id,
        generation,
        col: i32::from(run.x),
        row: i32::from(run.y),
        width,
        height,
        source: [sx0, sy0, sx1 - sx0, sy1 - sy0],
        offset: [(x0.round() - left) as u32, (y0.round() - top) as u32],
        cell_pixels: Some([cell_width, cell_height]),
        // Ghostty gives placeholder images a fixed layer, ignoring the virtual placement's z.
        z: -1,
    })
}

pub(in crate::terminal::vt) fn kitty_placeholder_diacritic_index(codepoint: u32) -> Option<u32> {
    let map = KITTY_PLACEHOLDER_DIACRITICS.get_or_init(|| {
        // Reuse Ghostty's vendored table so Herdr decodes the same placeholder
        // row/column diacritics that libghostty accepts.
        let source =
            include_str!("../../../../vendor/ghostty/src/terminal/kitty/graphics_unicode.zig");
        let mut map = HashMap::new();
        let mut in_table = false;
        for line in source.lines() {
            let line = line.trim();
            if line.starts_with("const diacritics:") {
                in_table = true;
                continue;
            }
            if !in_table {
                continue;
            }
            if line == "};" {
                break;
            }
            let Some(hex) = line
                .strip_prefix("0x")
                .and_then(|value| value.strip_suffix(','))
            else {
                continue;
            };
            if let Ok(value) = u32::from_str_radix(hex, 16) {
                map.insert(value, map.len() as u32);
            }
        }
        map
    });
    map.get(&codepoint).copied()
}

impl KittyVirtualRun {
    fn from_cell(cell: KittyVirtualCell) -> Self {
        Self {
            x: cell.x,
            y: cell.y,
            image_id_low: cell.image_id_low,
            image_id_high: cell.image_id_high,
            placement_id: cell.placement_id,
            row: cell.row.unwrap_or(0),
            col: cell.col.unwrap_or(0),
            width: 1,
        }
    }

    fn append(&mut self, cell: KittyVirtualCell) -> bool {
        if self.image_id_low != cell.image_id_low
            || self.placement_id != cell.placement_id
            || cell.row.is_some_and(|row| row != self.row)
            || cell.col.is_some_and(|col| col != self.col + self.width)
            || cell
                .image_id_high
                .is_some_and(|high| Some(high) != self.image_id_high)
        {
            return false;
        }
        self.width += 1;
        true
    }

    fn image_id(self) -> u32 {
        self.image_id_low | (self.image_id_high.unwrap_or(0) << 24)
    }
}

impl Vt {
    pub(super) fn kitty_virtual_image_placements(
        &self,
        graphics: GhosttyKittyGraphics,
        specs: &[KittyVirtualPlacementSpec],
    ) -> Vec<Placement> {
        if specs.is_empty() {
            return Vec::new();
        }
        let (mut width, mut height) = (0u32, 0u32);
        unsafe {
            ghostty_terminal_get(
                self.term,
                GHOSTTY_TERMINAL_DATA_WIDTH_PX,
                &mut width as *mut _ as *mut c_void,
            );
            ghostty_terminal_get(
                self.term,
                GHOSTTY_TERMINAL_DATA_HEIGHT_PX,
                &mut height as *mut _ as *mut c_void,
            );
        }
        let cell_width = (width / u32::from(self.cols.max(1))).max(1);
        let cell_height = (height / u32::from(self.rows.max(1))).max(1);
        let mut runs = Vec::new();
        for y in 0..self.rows {
            let Some(first) = self.grid_ref(GHOSTTY_POINT_TAG_VIEWPORT, 0, u32::from(y)) else {
                continue;
            };
            let mut row = GhosttyRow::default();
            let mut placeholders = false;
            unsafe {
                ghostty_grid_ref_row(&first, &mut row);
                ghostty_row_get(
                    row,
                    GHOSTTY_ROW_DATA_KITTY_VIRTUAL_PLACEHOLDER,
                    &mut placeholders as *mut _ as *mut c_void,
                );
            }
            if !placeholders {
                continue;
            }
            let mut current: Option<KittyVirtualRun> = None;
            for x in 0..self.cols {
                let cell = self
                    .grid_ref(GHOSTTY_POINT_TAG_VIEWPORT, x, u32::from(y))
                    .and_then(|grid_ref| kitty_virtual_cell(x, y, &grid_ref));
                match cell {
                    Some(cell) => {
                        if let Some(run) = current.as_mut() {
                            if run.append(cell) {
                                continue;
                            }
                            runs.push(*run);
                        }
                        current = Some(KittyVirtualRun::from_cell(cell));
                    }
                    None => {
                        if let Some(run) = current.take() {
                            runs.push(run);
                        }
                    }
                }
            }
            if let Some(run) = current {
                runs.push(run);
            }
        }
        let mut placements = Vec::new();
        for run in runs {
            let id = run.image_id();
            let Some(spec) = specs.iter().find(|spec| {
                spec.image_id == id
                    && (run.placement_id == 0 || spec.placement_id == run.placement_id)
            }) else {
                continue;
            };
            let image = unsafe { ghostty_kitty_graphics_image(graphics, id) };
            if image.is_null() {
                continue;
            }
            let (mut image_width, mut image_height, mut generation) = (0u32, 0u32, 0u64);
            unsafe {
                ghostty_kitty_graphics_image_get(
                    image,
                    GHOSTTY_KITTY_IMAGE_DATA_WIDTH,
                    &mut image_width as *mut _ as *mut c_void,
                );
                ghostty_kitty_graphics_image_get(
                    image,
                    GHOSTTY_KITTY_IMAGE_DATA_HEIGHT,
                    &mut image_height as *mut _ as *mut c_void,
                );
                ghostty_kitty_graphics_image_get(
                    image,
                    GHOSTTY_KITTY_IMAGE_DATA_GENERATION,
                    &mut generation as *mut _ as *mut c_void,
                );
            }
            let Some(placement) = kitty_virtual_placement_geometry(
                run,
                *spec,
                image_width,
                image_height,
                cell_width,
                cell_height,
                generation,
            ) else {
                continue;
            };

            // Extend the slice ending right above with the same source columns: one
            // sprite per image, as sprites meeting at a row edge show seams.
            let bottom = |p: &Placement| {
                i64::from(p.row) * i64::from(cell_height)
                    + i64::from(p.offset[1])
                    + i64::from(p.height)
            };
            let top =
                i64::from(placement.row) * i64::from(cell_height) + i64::from(placement.offset[1]);
            let above = placements.iter_mut().find(|p: &&mut Placement| {
                (
                    p.image,
                    p.generation,
                    p.col,
                    p.width,
                    p.offset[0],
                    p.cell_pixels,
                ) == (
                    placement.image,
                    placement.generation,
                    placement.col,
                    placement.width,
                    placement.offset[0],
                    placement.cell_pixels,
                ) && (p.source[0], p.source[2], p.source[1] + p.source[3])
                    == (
                        placement.source[0],
                        placement.source[2],
                        placement.source[1],
                    )
                    && bottom(p) == top
            });
            match above {
                Some(p) => {
                    p.height += placement.height;
                    p.source[3] += placement.source[3];
                }
                None => placements.push(placement),
            }
        }
        placements
    }
}
