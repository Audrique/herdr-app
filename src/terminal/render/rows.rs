//! Retain shaped terminal rows across frames and scrolls, keyed by source
//! cells, the ligature cursor and all settings that affect shaping.
use super::bidi::{BidiRow, bidi_row, bidi_shaping_order};
use super::fonts::{cell_font, ligature_features, needs_ligatures};
use super::glyphs::{fallback_icon, fallback_size};
use crate::terminal::hsla;
use crate::terminal::vt;
use gpui::*;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(PartialEq)]
struct DrawKey {
    font_size: u32,
    cell: Size<Pixels>,
    font: Font,
    bold_weight: u16,
    fonts_added: u64,
    ligatures: bool,
    rtl: bool,
}

pub(in crate::terminal) struct PaintedRows {
    key: DrawKey,
    rows: Vec<PaintedRow>,
}

impl PaintedRows {
    pub(in crate::terminal) fn prepare(
        last: Option<Self>,
        frame: &vt::Frame,
        cell: Size<Pixels>,
        window: &mut Window,
    ) -> Self {
        let settings = crate::workspace::settings::get();
        let key = DrawKey {
            font_size: crate::workspace::settings::font_size().to_bits(),
            cell,
            font: cell_font(false, false),
            bold_weight: settings.font_weight_bold,
            fonts_added: crate::workspace::settings::fonts_added(),
            ligatures: settings.font_ligatures,
            rtl: settings.terminal_rtl,
        };
        let cursor = frame.cursor_cell.filter(|_| key.ligatures);
        let last = last
            .filter(|last| last.key == key)
            .map(|last| last.rows)
            .unwrap_or_default();
        let rows = keep_rows(last, &frame.rows, cursor, |row, column| {
            row_ops(row, cell, column, window)
        });
        Self { key, rows }
    }

    pub(in crate::terminal) fn ops(&self) -> impl Iterator<Item = &[RowOp]> {
        self.rows.iter().map(|row| row.ops.as_slice())
    }
}

/// One piece of a row's drawing, in cells from the row's start.
pub(in crate::terminal) enum RowOp {
    Bg {
        from: usize,
        to: usize,
        color: Hsla,
        selected: bool,
    },
    Sprite {
        x: usize,
        text: String,
        color: Hsla,
    },
    Icon {
        x: usize,
        offset: Point<Pixels>,
        font: FontId,
        glyph: GlyphId,
        size: Pixels,
        color: Hsla,
    },
    Text {
        x: usize,
        line: Box<ShapedLine>,
    },
    /// An underline in its style and color, a strikethrough in the text's color.
    Decoration {
        from: usize,
        to: usize,
        underline: Option<(vt::Underline, Hsla)>,
        strike: Option<Hsla>,
    },
}

/// A row's drawing as last painted, with the cells and ligature cursor column
/// it was built from.
struct PaintedRow {
    cells: Rc<Vec<vt::Cell>>,
    cursor: Option<usize>,
    ops: Vec<RowOp>,
}

/// This frame's row drawings: a row that is the same `Rc` as one painted last
/// frame (`Vt::frame` keeps a row that didn't change, even when it moved) with
/// the same cursor column keeps its drawing; only the others are `build`.
/// Drawings are in cells from the row's start, so they move with their row.
fn keep_rows(
    last: Vec<PaintedRow>,
    rows: &[Rc<Vec<vt::Cell>>],
    cursor: Option<(u16, u16)>,
    mut build: impl FnMut(&[vt::Cell], Option<usize>) -> Vec<RowOp>,
) -> Vec<PaintedRow> {
    let column_at = |y| {
        cursor
            .filter(|(_, cy)| *cy as usize == y)
            .map(|(x, _)| x as usize)
    };
    if last.len() == rows.len()
        && last
            .iter()
            .zip(rows)
            .enumerate()
            .all(|(y, (saved, cells))| {
                Rc::ptr_eq(&saved.cells, cells) && saved.cursor == column_at(y)
            })
    {
        return last;
    }

    let mut kept: HashMap<_, _> = last
        .into_iter()
        .map(|p| ((Rc::as_ptr(&p.cells), p.cursor), p.ops))
        .collect();
    rows.iter()
        .enumerate()
        .map(|(y, row)| {
            let column = column_at(y);
            let ops = kept
                .remove(&(Rc::as_ptr(row), column))
                .unwrap_or_else(|| build(row, column));
            PaintedRow {
                cells: row.clone(),
                cursor: column,
                ops,
            }
        })
        .collect()
}

/// A row's drawing: its backgrounds, merged into runs of one color, then its
/// text in runs of one style (wide characters, sprites and icons on their own),
/// then its underlines and strikethroughs.
pub(in crate::terminal) fn row_ops(
    row: &[vt::Cell],
    cell: Size<Pixels>,
    cursor: Option<usize>,
    window: &mut Window,
) -> Vec<RowOp> {
    crate::bench::count(&crate::bench::ROWS);
    // Right-to-left text is drawn in visual order; the cursor follows its cell.
    let settings = crate::workspace::settings::get();
    let visual = if settings.terminal_rtl {
        bidi_row(row)
    } else {
        None
    };
    let (row, cursor) = match &visual {
        Some(BidiRow { cells, map, .. }) => (
            cells.as_slice(),
            cursor.and_then(|c| map.iter().position(|&l| l == c)),
        ),
        None => (row, cursor),
    };
    let map = visual.as_ref().map(|visual| visual.map.as_slice());
    let ligatures = settings.font_ligatures;
    let mut ops = Vec::new();
    row_backgrounds(row, &mut ops);
    row_foreground(row, cell, cursor, map, ligatures, window, &mut ops);
    row_decorations(row, &mut ops);
    ops
}

fn row_backgrounds(row: &[vt::Cell], ops: &mut Vec<RowOp>) {
    let mut x = 0;
    while x < row.len() {
        let Some(bg) = row[x].painted_bg() else {
            x += 1;
            continue;
        };
        let start = x;
        let selected = row[x].selection_bg.is_some();
        while x < row.len()
            && row[x].painted_bg() == Some(bg)
            && row[x].selection_bg.is_some() == selected
        {
            x += 1;
        }
        ops.push(RowOp::Bg {
            from: start,
            to: x,
            color: hsla(bg),
            selected,
        });
    }
}

fn row_foreground(
    row: &[vt::Cell],
    cell: Size<Pixels>,
    cursor: Option<usize>,
    map: Option<&[usize]>,
    ligatures: bool,
    window: &mut Window,
    ops: &mut Vec<RowOp>,
) {
    let mut x = 0;
    while x < row.len() {
        let start = x;
        let c = &row[start];
        // Consume the first cell before dispatch: every path must make progress,
        // even when a private-use character has no bundled icon glyph.
        x += 1;
        if c.text.is_empty() && c.underline.is_none() && !c.strike {
            continue;
        }
        let color = cell_color(c);
        if crate::terminal::graphics::is_sprite(&c.text) {
            ops.push(RowOp::Sprite {
                x: start,
                text: c.text.clone(),
                color,
            });
            continue;
        }
        let mut text_font = cell_font(c.bold, c.italic);
        if let Some(icon) = fallback_icon(&c.text, &text_font, window.text_system()) {
            // Fit missing icons from the bundled font by their outlines:
            // centered, as tall as fits, two cells wide when a space
            // follows (prompts, statuslines, file trees).
            let room = if row.get(x).is_none_or(|d| d.text.trim().is_empty()) {
                2.0
            } else {
                1.0
            };
            let (w, h) = (f32::from(cell.width) * room, f32::from(cell.height));
            let (gw, gh) = ((icon.x1 - icon.x0).max(1.0), (icon.y1 - icon.y0).max(1.0));
            // Up to ~1.5 cells of two, so it doesn't touch the next word.
            let scale = (w * if room > 1.0 { 0.75 } else { 0.9 } / gw).min(h * 0.72 / gh);
            // Centered in its own cell; a wider icon starts at the cell
            // and spills into the space after it.
            let cw = f32::from(cell.width);
            let left = ((cw - gw * scale) / 2.0).max(0.0) - icon.x0 * scale;
            let baseline = (h - gh * scale) / 2.0 + icon.y1 * scale;
            let font = window
                .text_system()
                .resolve_font(&font(crate::workspace::settings::SYMBOLS_FONT));
            let size = px(scale * icon.units_per_em);
            ops.push(RowOp::Icon {
                x: start,
                offset: point(px(left), px(baseline)),
                font,
                glyph: GlyphId(icon.id),
                size,
                color,
            });
            continue;
        }
        let fitted_size = fallback_size(c, &text_font, cell.width, window.text_system());
        // Shape the cursor cell separately, so its plain glyph doesn't cover a ligature.
        if !c.wide && fitted_size.is_none() && cursor != Some(start) {
            while x < row.len() {
                let d = &row[x];
                let same = !d.wide
                    && (!ligatures || d.painted_bg() == c.painted_bg())
                    && d.fg == c.fg
                    && d.bold == c.bold
                    && d.italic == c.italic
                    && d.faint == c.faint
                    && d.underline == c.underline
                    && d.strike == c.strike;
                // Bundled fallback icons are fitted separately from the text run.
                if !same
                    || cursor == Some(x)
                    || (d.text.is_empty() && d.underline.is_none() && !d.strike)
                    || crate::terminal::graphics::is_sprite(&d.text)
                    || fallback_icon(&d.text, &text_font, window.text_system()).is_some()
                    || fallback_size(d, &text_font, cell.width, window.text_system()).is_some()
                {
                    break;
                }
                x += 1;
            }
        }
        // Shape Arabic in reading order, retaining the visual cell coordinates.
        let mut text = String::with_capacity(x - start);
        let mut positions = Vec::with_capacity(x - start);
        let append = |index: usize| {
            let value = &row[index].text;
            positions.push((text.len(), cell.width * (index - start) as f32));
            text.push_str(if value.is_empty() { " " } else { value });
        };
        if map.is_some() && x - start > 1 {
            bidi_shaping_order(row, start..x, map)
                .into_iter()
                .for_each(append);
        } else {
            (start..x).for_each(append);
        }
        if text.trim_matches(' ').is_empty() && c.underline.is_none() && !c.strike {
            continue;
        }
        if ligatures && needs_ligatures(&text, &text_font) {
            text_font.features = ligature_features(true);
        }
        let run = TextRun {
            len: text.len(),
            font: text_font,
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let width = cell.width * if c.wide { 2.0 } else { (x - start) as f32 };
        let line = window
            .text_system()
            .shape_line(
                text.into(),
                fitted_size.unwrap_or_else(|| px(crate::workspace::settings::font_size())),
                &[run],
                None,
            )
            .with_cell_positions(&positions, width);
        ops.push(RowOp::Text {
            x: start,
            line: Box::new(line),
        });
    }
}

/// A cell's text color, dimmed when faint.
fn cell_color(c: &vt::Cell) -> Hsla {
    hsla(c.fg).opacity(if c.faint { 0.6 } else { 1.0 })
}

/// A row's underlines and strikethroughs, from its cells alone, so sprites,
/// icons and blanks get them too. Neighbours that look the same share one.
fn row_decorations(row: &[vt::Cell], ops: &mut Vec<RowOp>) {
    let mut x = 0;
    while x < row.len() {
        let c = &row[x];
        let start = x;
        x += if c.wide { 2 } else { 1 };
        if c.underline.is_none() && !c.strike {
            continue;
        }
        let color = cell_color(c);
        let underline = c.underline.map(|s| {
            (
                s,
                c.underline_color
                    .map_or(color, |u| hsla(u).opacity(color.a)),
            )
        });
        let strike = c.strike.then_some(color);
        match ops.last_mut() {
            Some(RowOp::Decoration {
                to,
                underline: u,
                strike: s,
                ..
            }) if *to == start && *u == underline && *s == strike => *to = x,
            _ => ops.push(RowOp::Decoration {
                from: start,
                to: x,
                underline,
                strike,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::terminal::vt::Vt;
    #[test]
    fn only_rows_that_changed_are_built_again() {
        use super::*;
        fn paint(
            last: Vec<PaintedRow>,
            vt: &mut Vt,
            ligatures: bool,
            built: &mut Vec<String>,
        ) -> Vec<PaintedRow> {
            let frame = vt.frame();
            let cursor = frame.cursor_cell.filter(|_| ligatures);
            keep_rows(last, &frame.rows, cursor, |row, _| {
                built.push(row.iter().map(|c| c.text.as_str()).collect());
                Vec::new()
            })
        }
        let mut vt = Vt::new(10, 4);
        let mut built = Vec::new();
        vt.write(b"a\r\nb\r\nc\r\nd");
        let painted = paint(Vec::new(), &mut vt, false, &mut built);
        assert_eq!(built, ["a", "b", "c", "d"]);

        built.clear();
        let unchanged = painted.as_ptr();
        let painted = paint(painted, &mut vt, false, &mut built);
        assert_eq!(painted.as_ptr(), unchanged, "reuse the whole row buffer");
        assert!(built.is_empty(), "nothing changed: {built:?}");

        // Output scrolls the screen: every row moved, one is new.
        vt.write(b"\r\ne");
        let painted = paint(painted, &mut vt, false, &mut built);
        assert_eq!(built, ["e"]);

        built.clear();
        vt.write(b"\x1b[2;1HC\x1b[4;2H");
        let painted = paint(painted, &mut vt, false, &mut built);
        assert_eq!(built, ["C"]);

        // With ligatures the cursor's row is shaped around it: the row it
        // leaves and the row it enters are built again.
        let painted = paint(painted, &mut vt, true, &mut built);
        built.clear();
        vt.write(b"\r\nf");
        paint(painted, &mut vt, true, &mut built);
        assert_eq!(built, ["e", "f"]);
    }
}
