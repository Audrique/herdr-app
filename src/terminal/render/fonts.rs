use crate::terminal::render::glyphs::glyph_x;
use gpui::*;
use std::cell::Cell;
use std::sync::Arc;

pub(in crate::terminal) fn ligature_features(enabled: bool) -> FontFeatures {
    static FEATURES: std::sync::LazyLock<[FontFeatures; 2]> = std::sync::LazyLock::new(|| {
        [0, 1].map(|value| {
            FontFeatures(Arc::new(vec![
                ("calt".into(), value),
                ("liga".into(), value),
                ("dlig".into(), 0),
            ]))
        })
    });
    FEATURES[usize::from(enabled)].clone()
}

pub(in crate::terminal) fn cell_font(bold: bool, italic: bool) -> Font {
    let mut f = font(crate::workspace::settings::terminal_font());
    f.features = ligature_features(false);
    let s = crate::workspace::settings::get();
    let weight = if bold {
        s.font_weight_bold
    } else {
        s.font_weight
    }
    .clamp(100, 900);
    f.weight = FontWeight(weight as f32);
    f.style = if italic {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    };
    f
}

// JetBrains Mono joins punctuation, so ordinary ASCII output can keep using
// the ligatures-off font even when the setting is enabled.
pub(in crate::terminal) fn needs_ligatures(text: &str, font: &Font) -> bool {
    font.family.as_ref() != crate::workspace::settings::DEFAULT_FONT
        || !text.is_ascii()
        || text
            .as_bytes()
            .windows(2)
            .any(|pair| pair[0].is_ascii_punctuation() && pair[1].is_ascii_punctuation())
}

#[derive(Clone, Copy, Debug)]
pub(in crate::terminal) struct CellMetrics {
    pub(in crate::terminal) size: Size<Pixels>,
    /// How far every glyph moves right in its cell, as Ghostty's `renderGlyph` (`glyph_x`).
    pub(in crate::terminal) glyph_x: Pixels,
    pub(in crate::terminal) baseline: Pixels,
    pub(in crate::terminal) underline: Pixels,
    pub(in crate::terminal) underline_thickness: Pixels,
    pub(in crate::terminal) strike: Pixels,
    pub(in crate::terminal) strike_thickness: Pixels,
}

pub(in crate::terminal) fn cell_metrics(window: &Window) -> CellMetrics {
    let ts = window.text_system();
    let id = ts.resolve_font(&cell_font(false, false));
    let (fs, scale) = (
        crate::workspace::settings::font_size(),
        window.scale_factor(),
    );
    #[derive(Clone, Copy, PartialEq)]
    struct MetricsKey {
        id: FontId,
        font_size: u32,
        scale: u32,
        line_height: u32,
        cell_width: u32,
    }
    thread_local!(static LAST: Cell<Option<(MetricsKey, CellMetrics)>> = const { Cell::new(None) });
    let s = crate::workspace::settings::get();
    let (line_height, cell_width) = (s.terminal_line_height, s.terminal_cell_width);
    let key = MetricsKey {
        id,
        font_size: fs.to_bits(),
        scale: scale.to_bits(),
        line_height: line_height.to_bits(),
        cell_width: cell_width.to_bits(),
    };
    if let Some((_, metrics)) = LAST.get().filter(|(last, _)| *last == key) {
        return metrics;
    }
    let metrics = font_cell_metrics(ts, id, fs, scale, line_height, cell_width);
    LAST.set(Some((key, metrics)));
    metrics
}

pub(in crate::terminal) fn font_cell_metrics(
    ts: &WindowTextSystem,
    id: FontId,
    fs: f32,
    scale: f32,
    line_height: f32,
    cell_width: f32,
) -> CellMetrics {
    // FreeType uses integer y_ppem for metrics; CoreText uses the requested size.
    let em = if cfg!(target_os = "macos") {
        fs * scale
    } else {
        (fs * scale).round().max(1.0)
    };
    let metrics = ts.font_metrics(id);
    let unit = em / metrics.units_per_em.max(1) as f32;
    let hhea_data = ts.font_table(id, *b"hhea");
    let os2_data = ts.font_table(id, *b"OS/2");
    let post_data = ts.font_table(id, *b"post");
    let hhea = hhea_data
        .as_deref()
        .and_then(ttf_parser::hhea::Table::parse);
    let os2 = os2_data.as_deref().and_then(ttf_parser::os2::Table::parse);
    let post = post_data
        .as_deref()
        .and_then(ttf_parser::post::Table::parse);
    // Match Ghostty's hhea / USE_TYPO_METRICS / typo / Windows fallback order.
    let (ascent, descent, gap) = if let Some(hhea) = hhea {
        if let Some(os2) = os2 {
            if os2.use_typographic_metrics() {
                (
                    os2.typographic_ascender() as f32,
                    os2.typographic_descender() as f32,
                    os2.typographic_line_gap() as f32,
                )
            } else if hhea.ascender != 0 || hhea.descender != 0 {
                (
                    hhea.ascender as f32,
                    hhea.descender as f32,
                    hhea.line_gap as f32,
                )
            } else if os2.typographic_ascender() != 0 || os2.typographic_descender() != 0 {
                (
                    os2.typographic_ascender() as f32,
                    os2.typographic_descender() as f32,
                    os2.typographic_line_gap() as f32,
                )
            } else {
                (
                    os2.windows_ascender() as f32,
                    -(os2.windows_descender() as f32),
                    0.0,
                )
            }
        } else {
            (
                hhea.ascender as f32,
                hhea.descender as f32,
                hhea.line_gap as f32,
            )
        }
    } else {
        (metrics.ascent, metrics.descent, metrics.line_gap)
    };
    let face_height = (ascent - descent + gap) * unit;
    let height = face_height.round().max(1.0);
    let baseline_bottom =
        (gap * unit / 2.0 - descent * unit - (height - face_height) / 2.0).round();
    let baseline = height - baseline_bottom;
    let face_baseline = gap * unit / 2.0 - descent * unit;
    let (height, top) = adjusted_cell_height(
        height,
        face_height,
        baseline_bottom - face_baseline,
        line_height,
    );
    let baseline = baseline + top;
    let measured_height = |ch| {
        ts.typographic_bounds(id, px(metrics.units_per_em as f32), ch)
            .ok()
            .map(|b| f32::from(b.size.height))
            .filter(|h| *h > 0.0)
    };
    let ex = os2
        .and_then(|o| o.x_height())
        .filter(|h| *h > 0)
        .map(|h| h as f32)
        .or_else(|| measured_height('x'))
        .unwrap_or_else(|| {
            let cap = os2
                .and_then(|o| o.capital_height())
                .filter(|h| *h > 0)
                .map(|h| h as f32)
                .or_else(|| measured_height('H'))
                .unwrap_or(ascent * 0.75);
            cap * 0.75
        });
    let ul = post.map(|p| p.underline_metrics);
    let st = os2.map(|o| o.strikeout_metrics());
    let ul_thick = ul
        .filter(|m| m.thickness > 0)
        .map_or(ex * unit * 0.15, |m| m.thickness as f32 * unit);
    let st_thick = st
        .filter(|m| m.thickness > 0)
        .map_or(ul_thick, |m| m.thickness as f32 * unit);
    let ul_pos = ul
        .filter(|m| m.thickness != 0 || m.position != 0)
        .map_or(-ul_thick, |m| m.position as f32 * unit);
    let st_pos = st
        .filter(|m| m.thickness != 0 || m.position != 0)
        .map_or((ex * unit + st_thick) * 0.5, |m| m.position as f32 * unit);
    let face_width = (' '..='~')
        .filter_map(|c| ts.advance(id, px(fs * scale), c).ok())
        .map(|s| f32::from(s.width))
        .reduce(f32::max)
        .unwrap_or(fs * scale * 0.6);
    // As Ghostty's adjust-cell-width: scale the rounded cell; glyph_x re-centres the face in it.
    let width = adjusted_cell_width(face_width.round().max(1.0), cell_width);
    CellMetrics {
        size: size(px(width / scale), px(height / scale)),
        glyph_x: px(glyph_x(width, face_width) / scale),
        baseline: px(baseline / scale),
        underline: px((baseline - ul_pos).round() / scale),
        underline_thickness: px(ul_thick.ceil().max(1.0) / scale),
        strike: px((baseline - st_pos).round() / scale),
        strike_thickness: px(st_thick.ceil().max(1.0) / scale),
    }
}

// Ghostty's `Metrics` modifier: the cell times (1 + percent / 100) in f64, rounded. Taking the
// product in f32 from the multiplier can land on the other side of a half pixel (30 px at 1.05).
pub(in crate::terminal) fn adjusted_cell_width(width: f32, multiplier: f32) -> f32 {
    let percent = ((f64::from(multiplier) - 1.0) * 100.0 * 1e4).round() / 1e4;
    ((f64::from(width) * (1.0 + percent / 100.0)).round() as f32).max(1.0)
}

// Ghostty puts an odd extra pixel on the edge that best centres the face.
pub(in crate::terminal) fn adjusted_cell_height(
    height: f32,
    face_height: f32,
    face_y: f32,
    multiplier: f32,
) -> (f32, f32) {
    let adjusted = (height * multiplier).round().max(1.0);
    let half = (adjusted - height) / 2.0;
    let top = if face_y - (height - face_height) / 2.0 > 0.0 {
        half.ceil()
    } else {
        half.floor()
    };
    (adjusted, top)
}

pub fn cell_size(window: &Window) -> Size<Pixels> {
    cell_metrics(window).size
}
