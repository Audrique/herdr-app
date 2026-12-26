pub(super) mod placeholders;

use crate::terminal::vt::Vt;
use crate::terminal::vt::images::placeholders::KittyVirtualPlacementSpec;
use ghostty_sys::*;
use std::ffi::c_void;

/// One kitty graphics image on screen, in cells of the viewport.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub image: u32,
    /// Changes whenever the image's pixels do (cache key).
    pub generation: u64,
    pub col: i32,
    pub row: i32,
    pub width: u32,
    pub height: u32,
    pub source: [u32; 4],
    pub offset: [u32; 2],
    /// Placeholder geometry uses integer cells; the view may use fractional cells.
    pub cell_pixels: Option<[u32; 2]>,
    pub z: i32,
}

impl Placement {
    pub fn pixel_geometry(&self, cell_width: f32, cell_height: f32, scale: f32) -> [f32; 4] {
        // Direct placements use device pixels, while placeholders scale with the cell.
        let [sx, sy] = self.cell_pixels.map_or([1.0 / scale; 2], |[w, h]| {
            [cell_width / w as f32, cell_height / h as f32]
        });
        [
            self.col as f32 * cell_width + self.offset[0] as f32 * sx,
            self.row as f32 * cell_height + self.offset[1] as f32 * sy,
            self.width as f32 * sx,
            self.height as f32 * sy,
        ]
    }
}

impl Vt {
    /// Images from the last painted frame stay visible while the program redraws.
    pub fn placements_for_paint(&mut self) -> &[Placement] {
        if self.shared.held_since.is_none() {
            self.drawn_placements = self.placements();
        }
        &self.drawn_placements
    }

    /// Visible kitty graphics placements, bottom layer first.
    pub fn placements(&self) -> Vec<Placement> {
        if let Some(placements) = self.placements_cache.borrow().as_ref() {
            return placements.clone();
        }
        let mut out = Vec::new();
        unsafe {
            let mut g: GhosttyKittyGraphics = std::ptr::null_mut();
            if ghostty_terminal_get(
                self.term,
                GHOSTTY_TERMINAL_DATA_KITTY_GRAPHICS,
                &mut g as *mut _ as *mut c_void,
            ) != GHOSTTY_SUCCESS
                || g.is_null()
            {
                return out;
            }
            let mut it: GhosttyKittyGraphicsPlacementIterator = std::ptr::null_mut();
            if ghostty_kitty_graphics_placement_iterator_new(std::ptr::null(), &mut it)
                != GHOSTTY_SUCCESS
            {
                return out;
            }
            let mut specs = Vec::new();
            if ghostty_kitty_graphics_get(
                g,
                GHOSTTY_KITTY_GRAPHICS_DATA_PLACEMENT_ITERATOR,
                &mut it as *mut _ as *mut c_void,
            ) == GHOSTTY_SUCCESS
            {
                while ghostty_kitty_graphics_placement_next(it) {
                    let (mut id, mut z, mut virt) = (0u32, 0i32, false);
                    ghostty_kitty_graphics_placement_get(
                        it,
                        GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_IMAGE_ID,
                        &mut id as *mut _ as *mut c_void,
                    );
                    ghostty_kitty_graphics_placement_get(
                        it,
                        GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_Z,
                        &mut z as *mut _ as *mut c_void,
                    );
                    ghostty_kitty_graphics_placement_get(
                        it,
                        GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_IS_VIRTUAL,
                        &mut virt as *mut _ as *mut c_void,
                    );
                    let img = ghostty_kitty_graphics_image(g, id);
                    if virt {
                        let (mut placement_id, mut columns, mut rows) = (0u32, 0u32, 0u32);
                        ghostty_kitty_graphics_placement_get(
                            it,
                            GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_PLACEMENT_ID,
                            &mut placement_id as *mut _ as *mut c_void,
                        );
                        ghostty_kitty_graphics_placement_get(
                            it,
                            GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_COLUMNS,
                            &mut columns as *mut _ as *mut c_void,
                        );
                        ghostty_kitty_graphics_placement_get(
                            it,
                            GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_ROWS,
                            &mut rows as *mut _ as *mut c_void,
                        );
                        specs.push(KittyVirtualPlacementSpec {
                            image_id: id,
                            placement_id,
                            columns,
                            rows,
                        });
                        continue;
                    }
                    if img.is_null() {
                        continue;
                    }
                    let mut info = GhosttyKittyGraphicsPlacementRenderInfo {
                        size: std::mem::size_of::<GhosttyKittyGraphicsPlacementRenderInfo>(),
                        ..Default::default()
                    };
                    if ghostty_kitty_graphics_placement_render_info(it, img, self.term, &mut info)
                        != GHOSTTY_SUCCESS
                        || !info.viewport_visible
                    {
                        continue;
                    }
                    let mut generation = 0u64;
                    ghostty_kitty_graphics_image_get(
                        img,
                        GHOSTTY_KITTY_IMAGE_DATA_GENERATION,
                        &mut generation as *mut _ as *mut c_void,
                    );
                    let mut offset = [0u32; 2];
                    ghostty_kitty_graphics_placement_get(
                        it,
                        GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_X_OFFSET,
                        &mut offset[0] as *mut _ as *mut c_void,
                    );
                    ghostty_kitty_graphics_placement_get(
                        it,
                        GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_Y_OFFSET,
                        &mut offset[1] as *mut _ as *mut c_void,
                    );
                    // Ghostty sizes placements using offsets clamped to the first cell.
                    offset[0] = offset[0].min(self.shared.size.cell_width.saturating_sub(1));
                    offset[1] = offset[1].min(self.shared.size.cell_height.saturating_sub(1));
                    out.push(Placement {
                        image: id,
                        generation,
                        col: info.viewport_col,
                        row: info.viewport_row,
                        width: info.pixel_width,
                        height: info.pixel_height,
                        source: [
                            info.source_x,
                            info.source_y,
                            info.source_width,
                            info.source_height,
                        ],
                        offset,
                        cell_pixels: None,
                        z,
                    });
                }
            }
            ghostty_kitty_graphics_placement_iterator_free(it);
            out.extend(self.kitty_virtual_image_placements(g, &specs));
        }
        out.sort_by_key(|p| p.z);
        *self.placements_cache.borrow_mut() = Some(out.clone());
        out
    }

    /// An image's pixels as BGRA (what GPUI uploads), cropped to `source`.
    pub fn image_bgra(&self, id: u32, source: [u32; 4]) -> Option<(u32, u32, Vec<u8>)> {
        unsafe {
            let mut g: GhosttyKittyGraphics = std::ptr::null_mut();
            ghostty_terminal_get(
                self.term,
                GHOSTTY_TERMINAL_DATA_KITTY_GRAPHICS,
                &mut g as *mut _ as *mut c_void,
            );
            let img = (!g.is_null())
                .then(|| ghostty_kitty_graphics_image(g, id))
                .filter(|i| !i.is_null())?;
            let (mut w, mut h, mut fmt) = (0u32, 0u32, GHOSTTY_KITTY_IMAGE_FORMAT_RGBA);
            let (mut ptr, mut len): (*const u8, usize) = (std::ptr::null(), 0);
            ghostty_kitty_graphics_image_get(
                img,
                GHOSTTY_KITTY_IMAGE_DATA_WIDTH,
                &mut w as *mut _ as *mut c_void,
            );
            ghostty_kitty_graphics_image_get(
                img,
                GHOSTTY_KITTY_IMAGE_DATA_HEIGHT,
                &mut h as *mut _ as *mut c_void,
            );
            ghostty_kitty_graphics_image_get(
                img,
                GHOSTTY_KITTY_IMAGE_DATA_FORMAT,
                &mut fmt as *mut _ as *mut c_void,
            );
            if ghostty_kitty_graphics_image_get(
                img,
                GHOSTTY_KITTY_IMAGE_DATA_DATA_PTR,
                &mut ptr as *mut _ as *mut c_void,
            ) != GHOSTTY_SUCCESS
                || ptr.is_null()
            {
                return None;
            }
            ghostty_kitty_graphics_image_get(
                img,
                GHOSTTY_KITTY_IMAGE_DATA_DATA_LEN,
                &mut len as *mut _ as *mut c_void,
            );
            let px = std::slice::from_raw_parts(ptr, len);
            let bpp = match fmt {
                GHOSTTY_KITTY_IMAGE_FORMAT_RGB => 3,
                GHOSTTY_KITTY_IMAGE_FORMAT_GRAY_ALPHA => 2,
                GHOSTTY_KITTY_IMAGE_FORMAT_GRAY => 1,
                _ => 4,
            };
            let [sx, sy, sw, sh] = source;
            let (sw, sh) = (sw.min(w.saturating_sub(sx)), sh.min(h.saturating_sub(sy)));
            if sw == 0 || sh == 0 {
                return None;
            }
            let mut out = Vec::with_capacity((sw * sh * 4) as usize);
            for y in sy..sy + sh {
                for x in sx..sx + sw {
                    let i = ((y * w + x) as usize) * bpp;
                    let p = px.get(i..i + bpp)?;
                    let (r, g, b, a) = match bpp {
                        4 => (p[0], p[1], p[2], p[3]),
                        3 => (p[0], p[1], p[2], 255),
                        2 => (p[0], p[0], p[0], p[1]),
                        _ => (p[0], p[0], p[0], 255),
                    };
                    out.extend_from_slice(&[b, g, r, a]);
                }
            }
            Some((sw, sh, out))
        }
    }
}
