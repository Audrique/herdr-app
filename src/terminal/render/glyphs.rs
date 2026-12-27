use crate::terminal::render::fonts::CellMetrics;
use crate::terminal::vt;
use gpui::*;

/// An icon's glyph in the bundled symbols font, with its outline's bounds in
/// font units (y up).
pub(in crate::terminal) struct IconGlyph {
    pub(in crate::terminal) id: u32,
    pub(in crate::terminal) units_per_em: f32,
    pub(in crate::terminal) x0: f32,
    pub(in crate::terminal) y0: f32,
    pub(in crate::terminal) x1: f32,
    pub(in crate::terminal) y1: f32,
}

/// Read from the font file itself, not through text shaping: shaping may
/// take the character from another installed font (old Nerd Fonts put a
/// squirrel where the markdown icon is now).
pub(in crate::terminal) fn icon_glyph(c: char) -> Option<IconGlyph> {
    thread_local! {
        static FACE: Option<ttf_parser::Face<'static>> = ttf_parser::Face::parse(crate::workspace::settings::SYMBOLS_FONT_FILE, 0).ok();
    }
    FACE.with(|face| {
        let face = face.as_ref()?;
        let id = face.glyph_index(c)?;
        let b = face.glyph_bounding_box(id)?;
        Some(IconGlyph {
            id: id.0 as u32,
            units_per_em: face.units_per_em() as f32,
            x0: b.x_min as f32,
            y0: b.y_min as f32,
            x1: b.x_max as f32,
            y1: b.y_max as f32,
        })
    })
}

/// A Nerd Font icon (Unicode private use areas).
fn is_icon(text: &str) -> bool {
    let mut chars = text.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if matches!(c as u32, 0xE000..=0xF8FF | 0xF0000..=0x10FFFD))
}

/// Keep the configured font’s icon proportions; only fit bundled fallback glyphs.
pub(in crate::terminal) fn fallback_icon(
    text: &str,
    font: &Font,
    ts: &gpui::TextSystem,
) -> Option<IconGlyph> {
    let c = text.chars().next().filter(|_| is_icon(text))?;
    let id = ts.resolve_font(font);
    if ts
        .advance(id, px(crate::workspace::settings::font_size()), c)
        .is_ok()
    {
        return None;
    }
    icon_glyph(c)
}

/// Ghostty's re-centring of glyphs in their cells (`renderGlyph`), in device
/// pixels: half the cell's difference from the face's unrounded advance.
/// CoreText (`font/face/coretext.zig`) keeps, when the cell is the narrower,
/// only the part under a whole pixel, so glyphs keep their subpixel phase
/// without sliding a pixel left; FreeType (`font/face/freetype.zig`) moves
/// only into a wider cell, by whole pixels, to keep hinting.
pub(in crate::terminal) fn glyph_x(cell_width: f32, face_width: f32) -> f32 {
    let dx = (cell_width - face_width) / 2.0;
    if cfg!(target_os = "macos") {
        if dx < 0.0 { dx - dx.trunc() } else { dx }
    } else if dx > 0.0 {
        dx.round()
    } else {
        0.0
    }
}

/// Where a cell's shaped text paints from: its baseline on the cell's, moved across by `glyph_x`.
pub(in crate::terminal) fn text_origin(
    line: &ShapedLine,
    origin: Point<Pixels>,
    metrics: CellMetrics,
) -> Point<Pixels> {
    let gpui_baseline = (metrics.size.height - line.ascent - line.descent) / 2.0 + line.ascent;
    origin + point(metrics.glyph_x, metrics.baseline - gpui_baseline)
}

pub(in crate::terminal) fn paint_cell_text(
    line: &ShapedLine,
    origin: Point<Pixels>,
    metrics: CellMetrics,
    window: &mut Window,
    cx: &mut App,
) {
    let origin = text_origin(line, origin, metrics);
    let _ = line.paint(
        origin,
        metrics.size.height,
        TextAlign::Left,
        None,
        window,
        cx,
    );
}

// Force-width shaping moves glyph origins, but does not resize fallback glyphs.
pub(in crate::terminal) fn fallback_size(
    c: &vt::Cell,
    font: &Font,
    width: Pixels,
    ts: &gpui::WindowTextSystem,
) -> Option<Pixels> {
    if c.wide || c.text.is_ascii() {
        return None;
    }
    let first = c.text.chars().next()?;
    let size = px(crate::workspace::settings::font_size());
    let primary = ts.resolve_font(font);
    if ts.advance(primary, size, first).is_ok() {
        return None;
    }
    let run = TextRun {
        len: c.text.len(),
        font: font.clone(),
        ..Default::default()
    };
    let line = ts.shape_line(c.text.clone().into(), size, &[run], None);
    (line.width() > width).then(|| size * f32::from(width) / f32::from(line.width()))
}
