use crate::terminal::grid::pad;
use crate::terminal::input::scroll::{scrollbar_lane, scrollbar_thumb};
use crate::terminal::render::bidi::{BidiRow, bidi_row, bidi_visual_runs};
use crate::terminal::render::fonts::{cell_font, cell_metrics};
use crate::terminal::render::glyphs::paint_cell_text;
use crate::terminal::render::padding::{GridEdge, padding_runs};
use crate::terminal::render::rows::{PaintedRows, RowOp};
use crate::terminal::vt::CursorShape;
use crate::terminal::{Grid, hsla, vt};
use gpui::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

pub(in crate::terminal) fn paint_size_hatch(
    pane: Bounds<Pixels>,
    content: Bounds<Pixels>,
    window: &mut Window,
) {
    let border = crate::workspace::settings::color("border");
    let hatch = |bounds: Bounds<Pixels>, window: &mut Window| {
        let mut path = PathBuilder::stroke(px(0.75));
        let mut x = bounds.left() - bounds.size.height;
        // Keep the diagonal phase constant across both clipped strips.
        x -= px(f32::from(x + bounds.bottom() - pane.left() - pane.top()).rem_euclid(10.0));
        while x < bounds.right() {
            path.move_to(point(x, bounds.bottom()));
            path.line_to(point(x + bounds.size.height, bounds.top()));
            x += px(10.0);
        }
        if let Ok(path) = path.build() {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                window.paint_path(path, border.opacity(0.42));
            });
        }
    };
    if content.right() < pane.right() {
        let unused = Bounds::from_corners(
            point(content.right(), pane.top()),
            point(pane.right(), content.bottom()),
        );
        hatch(unused, window);
        window.paint_quad(fill(
            Bounds::new(unused.origin, size(px(1.0), unused.size.height)),
            border,
        ));
    }
    if content.bottom() < pane.bottom() {
        let unused =
            Bounds::from_corners(point(pane.left(), content.bottom()), pane.bottom_right());
        hatch(unused, window);
        let edge_width = (content.size.width + px(1.0)).min(unused.size.width);
        window.paint_quad(fill(
            Bounds::new(unused.origin, size(edge_width, px(1.0))),
            border,
        ));
    }
}

pub(in crate::terminal) fn paint_grid(
    bounds: Bounds<Pixels>,
    grid: &Rc<RefCell<Grid>>,
    focused: bool,
    frame: Option<vt::Frame>,
    window: &mut Window,
    cx: &mut App,
) {
    #[derive(PartialEq)]
    enum ImageLayer {
        BelowBackground,
        BelowText,
        AboveText,
    }

    crate::bench::count(&crate::bench::GRID);
    let mut g = grid.borrow_mut();
    let cell = g.cell;
    let metrics = cell_metrics(window);
    let (pad_x, pad_y) = pad();
    // Rows rarely fill the height exactly: split what's left above and below.
    let spare =
        (f32::from(bounds.size.height) - 2.0 * pad_y - f32::from(cell.height) * g.vt.rows as f32)
            .max(0.0);
    let scale = window.scale_factor();
    let frame = frame.unwrap_or_else(|| g.vt.frame());
    let padding = g
        .padding
        .as_ref()
        .filter(|_| frame.alt_screen)
        .map(|padding| padding.choice.flatten());
    let snap = |v: Pixels| px((f32::from(v) * scale).round() / scale);
    let origin = bounds.origin + point(px(pad_x), px(pad_y + (spare / 2.0).floor()));
    let origin = point(snap(origin.x), snap(origin.y));
    g.origin = origin;
    let held = g.vt.render_hold_deadline().is_some();
    let placements = g.vt.placements_for_paint().to_vec();
    let mut images = Vec::new();
    let mut keep = std::collections::HashSet::new();
    for p in &placements {
        let key = (p.image, p.generation, p.source);
        keep.insert(key);
        if !held
            && !g.images.contains_key(&key)
            && let Some((w, h, bgra)) = g.vt.image_bgra(p.image, p.source)
            && let Some(buf) = image::RgbaImage::from_raw(w, h, bgra)
        {
            g.images.insert(
                key,
                Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
                    buf
                )])),
            );
        }
        if let Some(img) = g.images.get(&key) {
            let [x, y, width, height] =
                p.pixel_geometry(f32::from(cell.width), f32::from(cell.height), scale);
            let pos = origin + point(px(x), px(y));
            // Placeholder runs contain no text and keep their fixed layer.
            let layer = if p.cell_pixels.is_some() || p.z >= 0 {
                ImageLayer::AboveText
            } else if p.z < i32::MIN / 2 {
                ImageLayer::BelowBackground
            } else {
                ImageLayer::BelowText
            };
            images.push((
                layer,
                Bounds::new(pos, size(px(width), px(height))),
                img.clone(),
            ));
        }
    }
    g.images.retain(|k, _| keep.contains(k));
    let link_spans = g.link_spans.clone();
    let marked = g.marked.clone();
    drop(g);

    window.paint_quad(fill(
        bounds,
        hsla(frame.bg).opacity(crate::workspace::settings::get().terminal_opacity),
    ));
    let at = |x: usize, y: usize| origin + point(cell.width * x as f32, cell.height * y as f32);
    // Edges round to device pixels, so cells side by side meet without seams.
    let snap_box = |b: Bounds<Pixels>| {
        let (x0, x1) = (snap(b.origin.x), snap(b.origin.x + b.size.width));
        let (y0, y1) = (snap(b.origin.y), snap(b.origin.y + b.size.height));
        Bounds::new(point(x0, y0), size(x1 - x0, y1 - y0))
    };
    let paint_images = |layer: ImageLayer, window: &mut Window| {
        for (image_layer, b, img) in &images {
            if *image_layer == layer {
                let _ = window.paint_image(*b, *b, Corners::default(), img.clone(), 0, false);
            }
        }
    };
    paint_images(ImageLayer::BelowBackground, window);
    if let Some(padding_base) = padding {
        // Match the base quad at the pane edges and the cell quads at the grid edges.
        let snap_outer = |v: Pixels| {
            let device = f32::from(v) * scale;
            px((device.abs() - 0.5).ceil().copysign(device) / scale)
        };
        let pane = Bounds::from_corners(
            point(snap_outer(bounds.left()), snap_outer(bounds.top())),
            point(snap_outer(bounds.right()), snap_outer(bounds.bottom())),
        );
        let cols = frame.rows.first().map_or(0, |row| row.len());
        let grid_end = at(cols, frame.rows.len());
        let (left, right, top, bottom) = (pane.left(), pane.right(), pane.top(), pane.bottom());
        padding_runs(&frame, padding_base, |edge, run, color| {
            let (start, end) = (run.start, run.end);
            let (a, b) = match edge {
                GridEdge::Top | GridEdge::Bottom => {
                    let x0 = if start == 0 { left } else { at(start, 0).x };
                    let x1 = if end == cols { right } else { at(end, 0).x };
                    let (y0, y1) = if edge == GridEdge::Top {
                        (top, origin.y)
                    } else {
                        (grid_end.y, bottom)
                    };
                    (point(x0, y0), point(x1, y1))
                }
                GridEdge::Left => (point(left, at(0, start).y), point(origin.x, at(0, end).y)),
                GridEdge::Right => (
                    point(grid_end.x, at(0, start).y),
                    point(right, at(0, end).y),
                ),
            };
            if a.x < b.x && a.y < b.y {
                let b = snap_box(Bounds::from_corners(a, b)).intersect(&pane);
                window.paint_quad(fill(b, color));
            }
        });
    }

    let settings = crate::workspace::settings::get();
    let last = grid.borrow_mut().painted.take();
    let painted = PaintedRows::prepare(last, &frame, cell, window);

    let mut selection = Vec::new();
    for (y, ops) in painted.ops().enumerate() {
        for op in ops {
            if let RowOp::Bg {
                from,
                to,
                color,
                selected,
            } = op
            {
                let b = Bounds::new(
                    at(*from, y),
                    size(cell.width * (to - from) as f32, cell.height),
                );
                let quad = fill(snap_box(b), *color);
                if *selected {
                    selection.push(quad);
                } else {
                    window.paint_quad(quad);
                }
            }
        }
    }
    paint_images(ImageLayer::BelowText, window);

    // Keep selection and search highlights visible over negative-z images.
    for quad in selection {
        window.paint_quad(quad);
    }
    // Cells and columns in the frame are logical; a right-to-left row shows them reordered.
    let visual_row = |y: usize| {
        if settings.terminal_rtl {
            frame.rows.get(y).and_then(|row| bidi_row(row))
        } else {
            None
        }
    };
    let visual_column = |x: u16, y: u16| {
        visual_row(y as usize)
            .and_then(|visual| visual.map.iter().position(|&l| l == x as usize))
            .unwrap_or(x as usize)
    };
    for selected in [false, true] {
        for span in frame
            .search_spans
            .iter()
            .filter(|span| span.selected == selected)
        {
            let y = span.row as usize;
            let Some(row) = frame.rows.get(y) else {
                continue;
            };
            let start = span.start as usize;
            let end = (span.end as usize + 1).min(row.len());
            if start >= end {
                continue;
            }
            let opacity = if selected { 0.55 } else { 0.28 };
            let highlight = crate::workspace::settings::color("accent").opacity(opacity);
            let runs = visual_row(y).map(|visual| bidi_visual_runs(&visual.map, start, end - 1));
            for &(from, to) in runs.as_deref().unwrap_or(&[(start, end - 1)]) {
                let b = Bounds::new(
                    at(from, y),
                    size(cell.width * (to + 1 - from) as f32, cell.height),
                );
                window.paint_quad(fill(snap_box(b), highlight));
            }
        }
    }
    for (y, ops) in painted.ops().enumerate() {
        for op in ops {
            match op {
                RowOp::Bg { .. } => {}
                RowOp::Sprite { x, text, color } => crate::terminal::render::sprites::paint(
                    text,
                    Bounds::new(at(*x, y), cell),
                    *color,
                    window,
                ),
                RowOp::Icon {
                    x,
                    offset,
                    font,
                    glyph,
                    size,
                    color,
                } => {
                    let _ = window.paint_glyph(at(*x, y) + *offset, *font, *glyph, *size, *color);
                }
                RowOp::Text { x, line } => {
                    paint_cell_text(line, at(*x, y), metrics, window, cx);
                }
                RowOp::Decoration {
                    from,
                    to,
                    underline,
                    strike,
                } => {
                    let width = cell.width * (to - from) as f32;
                    let line = |offset: Pixels, thickness: Pixels| {
                        snap_box(Bounds::new(
                            at(*from, y) + point(px(0.0), offset),
                            size(width, thickness),
                        ))
                    };
                    let (top, thick) = (metrics.underline, metrics.underline_thickness);
                    match *underline {
                        None => {}
                        Some((vt::Underline::Single, color)) => {
                            window.paint_quad(fill(line(top, thick), color))
                        }
                        Some((vt::Underline::Double, color)) => {
                            // A line above and a line below where the single one is, as Ghostty draws it.
                            let top = top.min(cell.height - thick * 2.0);
                            window.paint_quad(fill(line(top - thick, thick), color));
                            window.paint_quad(fill(line(top + thick, thick), color));
                        }
                        Some((vt::Underline::Curly, color)) => {
                            // GPUI's wave is three thicknesses tall, around its middle.
                            let offset = (top - thick).min(cell.height - thick * 3.0);
                            let style = UnderlineStyle {
                                thickness: thick,
                                color: Some(color),
                                wavy: true,
                            };
                            window.paint_underline(
                                at(*from, y) + point(px(0.0), offset),
                                width,
                                &style,
                            );
                        }
                        Some((vt::Underline::Dotted, color)) => {
                            // Dots wider than the line and about a dot apart, at least one a cell, as Ghostty draws them.
                            let (width, radius) = (
                                f32::from(cell.width) * scale,
                                std::f32::consts::FRAC_1_SQRT_2 * f32::from(thick) * scale,
                            );
                            let count = (width / (4.0 * radius))
                                .ceil()
                                .min((width / (3.0 * radius)).floor())
                                .min((width / (2.0 * radius + 1.0)).floor())
                                .max(1.0);
                            let (step, dot) = (cell.width / count, px(2.0 * radius / scale));
                            let offset = (top + (thick - dot) / 2.0).min(cell.height - dot);
                            for i in 0..(to - from) * count as usize {
                                let b = Bounds::new(
                                    at(*from, y)
                                        + point(step * (i as f32 + 0.5) - dot / 2.0, offset),
                                    size(dot, dot),
                                );
                                window.paint_quad(fill(b, color).corner_radii(dot / 2.0));
                            }
                        }
                        Some((vt::Underline::Dashed, color)) => {
                            // In every cell a dash, a gap, and the start of the next dash, as Ghostty draws it.
                            let width = f32::from(cell.width) * scale;
                            let dash = (width / 3.0).floor() + 1.0;
                            for x in *from..*to {
                                for (start, len) in [
                                    (0.0, dash.min(width)),
                                    (2.0 * dash, (width - 2.0 * dash).max(0.0)),
                                ] {
                                    let b = Bounds::new(
                                        at(x, y) + point(px(start / scale), top),
                                        size(px(len / scale), thick),
                                    );
                                    window.paint_quad(fill(snap_box(b), color));
                                }
                            }
                        }
                    }
                    if let Some(color) = *strike {
                        window.paint_quad(fill(
                            line(metrics.strike, metrics.strike_thickness),
                            color,
                        ));
                    }
                }
            }
        }
    }
    grid.borrow_mut().painted = Some(painted);

    for &(y, x0, x1) in &link_spans {
        let Some(row) = frame.rows.get(y as usize) else {
            continue;
        };
        let color = row
            .get(x0 as usize)
            .map_or(hsla(vt::theme().fg), |c| hsla(c.fg));
        let (x0, x1) = (x0 as usize, (x1 as usize + 1).min(row.len()));
        if x0 >= x1 {
            continue;
        }
        let runs = visual_row(y as usize).map(|visual| bidi_visual_runs(&visual.map, x0, x1 - 1));
        for &(from, to) in runs.as_deref().unwrap_or(&[(x0, x1 - 1)]) {
            let line = Bounds::new(
                at(from, y as usize) + point(px(0.0), metrics.underline),
                size(
                    cell.width * (to + 1 - from) as f32,
                    metrics.underline_thickness,
                ),
            );
            window.paint_quad(fill(snap_box(line), color));
        }
    }

    paint_images(ImageLayer::AboveText, window);

    if let Some(cur) = frame.cursor {
        let (x, y) = (cur.x as usize, cur.y as usize);
        // The cursor stays on its logical cell, wherever that shows.
        let shown = visual_row(y);
        let (x, row) = match &shown {
            Some(BidiRow { cells, map, .. }) => (
                map.iter().position(|&l| l == x).unwrap_or(x),
                Some(cells.as_slice()),
            ),
            None => (x, frame.rows.get(y).map(|r| r.as_slice())),
        };
        let wide = row.and_then(|r| r.get(x)).is_some_and(|c| c.wide);
        let w = cell.width * if wide { 2.0 } else { 1.0 };
        let color = hsla(cur.color);
        let p = at(x, y);
        match (focused, cur.shape) {
            (true, CursorShape::Block) => {
                window.paint_quad(fill(snap_box(Bounds::new(p, size(w, cell.height))), color));
                if let Some(c) = row.and_then(|r| r.get(x)).filter(|c| !c.text.is_empty()) {
                    let run = TextRun {
                        len: c.text.len(),
                        font: cell_font(c.bold, c.italic),
                        color: hsla(frame.bg),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let line = window.text_system().shape_line(
                        c.text.clone().into(),
                        px(crate::workspace::settings::font_size()),
                        &[run],
                        None,
                    );
                    paint_cell_text(&line, p, metrics, window, cx);
                }
            }
            (true, CursorShape::Bar) => window.paint_quad(fill(
                snap_box(Bounds::new(p, size(px(2.0), cell.height))),
                color,
            )),
            (true, CursorShape::Underline) => window.paint_quad(fill(
                snap_box(Bounds::new(
                    p + point(px(0.0), cell.height - px(2.0)),
                    size(w, px(2.0)),
                )),
                color,
            )),
            _ => window.paint_quad(outline(
                snap_box(Bounds::new(p, size(w, cell.height))),
                color,
                BorderStyle::Solid,
            )),
        }
    }
    // What an input method is composing, at the cursor (hidden or not):
    // underlined, on the terminal's background so the cells under it don't
    // show through.
    if let (Some((cx_, cy_)), Some(text)) = (frame.cursor_cell, marked.filter(|t| !t.is_empty())) {
        let p = at(visual_column(cx_, cy_), cy_ as usize);
        let fg = hsla(vt::theme().fg);
        let run = TextRun {
            len: text.len(),
            font: cell_font(false, false),
            color: fg,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(
            text.into(),
            px(crate::workspace::settings::font_size()),
            &[run],
            None,
        );
        window.paint_quad(fill(
            snap_box(Bounds::new(p, size(line.width, cell.height))),
            hsla(frame.bg),
        ));
        paint_cell_text(&line, p, metrics, window, cx);
        let underline = Bounds::new(
            p + point(px(0.0), metrics.underline),
            size(line.width, metrics.underline_thickness),
        );
        window.paint_quad(fill(snap_box(underline), fg));
    }
    {
        let mut g = grid.borrow_mut();
        g.cursor_at = frame
            .cursor_cell
            .map(|(x, y)| Bounds::new(at(visual_column(x, y), y as usize), cell));
        // As in Herdr, hide on the alternate screen and below five columns.
        g.thumb = None;
        g.track = None;
        let sb = g.vt.scrollbar();
        let track = f32::from(cell.height) * f32::from(g.vt.rows);
        if crate::workspace::settings::get().pane_scrollbars
            && !g.vt.alt_screen()
            && g.vt.cols > 4
            && let Some((top, len)) =
                scrollbar_thumb(sb.total, sb.offset, sb.len, track, f32::from(cell.height))
        {
            let lane = scrollbar_lane(bounds, origin, cell.width * f32::from(g.vt.cols), px(track));
            let w = px(4.0);
            let x = lane.origin.x + lane.size.width - w - px(2.0);
            let color = crate::workspace::settings::color("muted");
            let rail = Bounds::new(
                point(x + w / 2.0 - px(0.5), origin.y),
                size(px(1.0), px(track)),
            );
            window.paint_quad(fill(snap_box(rail), color.opacity(0.35)));
            let thumb = Bounds::new(point(x, origin.y + px(top)), size(w, px(len)));
            window.paint_quad(fill(snap_box(thumb), color).corner_radii(w / 2.0));
            g.thumb = Some(Bounds::new(
                point(lane.origin.x, thumb.origin.y),
                size(lane.size.width, thumb.size.height),
            ));
            g.track = Some(lane);
        }
    }
}
