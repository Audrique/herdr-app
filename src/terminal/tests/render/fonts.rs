use crate::terminal::render::fonts::CellMetrics;
#[cfg(target_os = "linux")]
use crate::terminal::render::fonts::{
    adjusted_cell_width, cell_font, font_cell_metrics, ligature_features,
};
use crate::terminal::render::glyphs::{glyph_x, text_origin};
#[cfg(target_os = "linux")]
use crate::terminal::render::rows::{RowOp, row_ops};

// The native macOS text system is private to GPUI; creating MacPlatform here
// requires the main thread. Exercise real shaping directly on Linux instead.
#[cfg(target_os = "linux")]
#[test]
fn ligatures_change_glyphs_without_moving_terminal_cells() {
    use crate::terminal::*;
    use std::borrow::Cow;

    let system = Arc::new(TextSystem::new(Arc::new(
        gpui_wgpu::CosmicTextSystem::new_without_system_fonts(
            crate::workspace::settings::DEFAULT_FONT,
        ),
    )));
    system
        .add_fonts(vec![Cow::Borrowed(include_bytes!(
            "../../../../assets/fonts/JetBrainsMono-Variable.ttf"
        ))])
        .unwrap();
    let text_system = WindowTextSystem::new(system);
    let original = crate::workspace::settings::get();
    let mut settings = (*original).clone();
    settings.font_family = crate::workspace::settings::DEFAULT_FONT.into();
    for font_size in [px(10.0), px(14.0), px(24.0), px(36.0)] {
        for text in ["a=>b", "a!=b", "a===b", "a->b", "a<=b", "a>=b", "a|>b"] {
            let mut variants = Vec::new();
            for enabled in [false, true] {
                settings.font_ligatures = enabled;
                crate::workspace::settings::set(settings.clone());
                let mut font = cell_font(false, false);
                font.features = ligature_features(enabled);
                let font_id = text_system.resolve_font(&font);
                let width = text_system.advance(font_id, font_size, 'M').unwrap().width;
                let run = TextRun {
                    len: text.len(),
                    font,
                    ..Default::default()
                };
                let line = text_system.shape_line(
                    text.into(),
                    font_size,
                    std::slice::from_ref(&run),
                    Some(width),
                );

                assert!(
                    f32::from(line.width() - width * text.len() as f32).abs() < 0.1,
                    "{text}: width drift"
                );
                let glyphs: Vec<_> = line.runs.iter().flat_map(|run| &run.glyphs).collect();
                for glyph in &glyphs {
                    assert!(
                        f32::from(glyph.position.x - width * glyph.index as f32).abs() < 0.1,
                        "{text}: glyph drift"
                    );
                }
                variants.push(glyphs.iter().map(|glyph| glyph.id).collect::<Vec<_>>());
                let cell = px(f32::from(width).round());
                let positions: Vec<_> = (0..text.len()).map(|i| (i, cell * i as f32)).collect();
                let aligned = text_system
                    .shape_line(text.into(), font_size, &[run], None)
                    .with_cell_positions(&positions, cell * text.len() as f32);
                for glyph in aligned.runs.iter().flat_map(|run| &run.glyphs) {
                    assert!(
                        (f32::from(glyph.position.x - cell * glyph.index as f32)).abs() < 0.1,
                        "{text}: rounded grid drift"
                    );
                }
            }
            assert_ne!(
                variants[0], variants[1],
                "{text}: ligatures must change the glyphs"
            );
        }
    }
    crate::workspace::settings::set((*original).clone());
}

#[cfg(target_os = "linux")]
#[test]
fn ghostty_cells_and_clusters_at_fractional_scales() {
    use crate::terminal::*;
    use std::borrow::Cow;
    let system = Arc::new(TextSystem::new(Arc::new(
        gpui_wgpu::CosmicTextSystem::new_without_system_fonts(
            crate::workspace::settings::DEFAULT_FONT,
        ),
    )));
    system
        .add_fonts(vec![Cow::Borrowed(include_bytes!(
            "../../../../assets/fonts/JetBrainsMono-Variable.ttf"
        ))])
        .unwrap();
    let ts = WindowTextSystem::new(system);
    let font = font(crate::workspace::settings::DEFAULT_FONT);
    let id = ts.resolve_font(&font);
    // Ghostty's font tables at 14/16px; zoom and display scaling use physical cells.
    for (fs, scale, width, height, baseline) in [
        (14., 1., 8., 18., 14.),
        (16., 1., 10., 21., 16.),
        (14., 1.25, 11., 24., 19.),
        (14., 1.5, 13., 28., 22.),
        (14., 2., 17., 37., 29.),
        (16., 0.9, 9., 18., 14.),
        (16., 1.1, 11., 24., 19.),
        (13.5, 1., 8., 18., 14.),
    ] {
        let metrics = font_cell_metrics(&ts, id, fs, scale, 1.0, 1.0);
        assert_eq!(metrics.size.map(|v| v * scale), size(px(width), px(height)));
        assert_eq!(metrics.baseline * scale, px(baseline));
        for multiplier in [0.8, 1.3, 2.0] {
            let adjusted = font_cell_metrics(&ts, id, fs, scale, multiplier, 1.0);
            assert_eq!(adjusted.size.width, metrics.size.width);
            assert_eq!(
                adjusted.size.height * scale,
                px((height * multiplier).round())
            );
            let shift = adjusted.baseline - metrics.baseline;
            let half = (f32::from(adjusted.size.height - metrics.size.height) * scale) / 2.0;
            let physical_shift = f32::from(shift) * scale;
            assert!(
                (physical_shift - half.floor()).abs() < 1e-4
                    || (physical_shift - half.ceil()).abs() < 1e-4
            );
            assert!((f32::from(adjusted.underline - metrics.underline - shift)).abs() < 1e-4);
            assert!((f32::from(adjusted.strike - metrics.strike - shift)).abs() < 1e-4);
            assert_eq!(adjusted.underline_thickness, metrics.underline_thickness);
        }
        for multiplier in [0.8, 0.95, 1.3, 2.0] {
            let adjusted = font_cell_metrics(&ts, id, fs, scale, 1.0, multiplier);
            assert_eq!(adjusted.size.height, metrics.size.height);
            assert_eq!(
                adjusted.size.width * scale,
                px(adjusted_cell_width(width, multiplier))
            );
            assert_eq!(
                (adjusted.baseline, adjusted.underline, adjusted.strike),
                (metrics.baseline, metrics.underline, metrics.strike)
            );
        }
        let text = "H".repeat(60);
        let run = TextRun {
            len: text.len(),
            font: font.clone(),
            ..Default::default()
        };
        let positions: Vec<_> = (0..60)
            .map(|i| (i, metrics.size.width * i as f32))
            .collect();
        let line = ts
            .shape_line(text.into(), px(fs), &[run], None)
            .with_cell_positions(&positions, metrics.size.width * 60.);
        for glyph in line.runs.iter().flat_map(|r| &r.glyphs) {
            assert_eq!(glyph.position.x, metrics.size.width * glyph.index as f32);
        }
    }
    // Two code points in one terminal cell retain their shaped relative offset.
    let text = "x\u{301}b";
    let run = TextRun {
        len: text.len(),
        font,
        ..Default::default()
    };
    let line = ts.shape_line(text.into(), px(14.), &[run], None);
    let original: Vec<_> = line
        .runs
        .iter()
        .flat_map(|r| &r.glyphs)
        .map(|g| (g.index, g.position.x))
        .collect();
    assert!(
        original.iter().filter(|(index, _)| *index < 3).count() >= 2,
        "fixture must shape a separate combining mark"
    );
    let aligned = line.with_cell_positions(&[(0, px(0.)), (3, px(8.))], px(16.));
    let glyphs: Vec<_> = aligned.runs.iter().flat_map(|r| &r.glyphs).collect();
    for ((index, x), glyph) in original.iter().zip(&glyphs) {
        if *index < 3 {
            assert_eq!(glyph.position.x - glyphs[0].position.x, *x - original[0].1);
        } else {
            assert_eq!(glyph.position.x, px(8.));
        }
    }
}

/// Ghostty's `renderGlyph` move, in device pixels: half the cell's difference
/// from the face; CoreText keeps only the part under a whole pixel when the cell
/// is narrower, FreeType moves only into a wider cell, by whole pixels.
#[test]
fn glyph_x_recentres_glyphs_as_ghostty() {
    // (cell, face, CoreText, FreeType), device px
    for (cell, face, core_text, free_type) in [
        (7.0, 7.2, -0.1, 0.0),   // JetBrains Mono 12 pt at 1x
        (14.0, 14.4, -0.2, 0.0), // and at 2x
        (8.0, 8.0, 0.0, 0.0),
        (7.0, 9.6, -0.3, 0.0), // -1.3: the whole pixel is dropped
        (8.0, 7.6, 0.2, 0.0),  // a wider cell: all the way, or the nearest whole pixel
        (9.0, 7.2, 0.9, 1.0),
    ] {
        let want = if cfg!(target_os = "macos") {
            core_text
        } else {
            free_type
        };
        let got = crate::terminal::render::glyphs::glyph_x(cell, face);
        assert!(
            (got - want).abs() < 1e-5,
            "cell {cell}, face {face}: {got}, want {want}"
        );
    }
}

/// Text painted on a cell starts `glyph_x` across from it, every glyph of the line
/// with it (their cell positions come from `with_cell_positions`). gpui places a
/// glyph on the nearest quarter device pixel, ties toward zero (`Window::paint_glyph`),
/// so JetBrains Mono 12 pt's -0.1 px CoreText move disappears at 1x and is -0.25
/// device px at 2x, as in Ghostty.
#[test]
fn cell_text_paints_glyph_x_across_from_its_cell() {
    use crate::terminal::*;
    let quarter = |v: f32| (v.abs() * 4.0 - 0.5).ceil().copysign(v) / 4.0;
    let line = ShapedLine::default();
    for (scale, device) in [(1.0, 0.0), (2.0, -0.25)] {
        let metrics = CellMetrics {
            size: size(px(7.0), px(17.0)),
            glyph_x: px(glyph_x(7.0 * scale, 7.2 * scale) / scale),
            baseline: px(13.0),
            underline: px(15.0),
            underline_thickness: px(1.0),
            strike: px(9.0),
            strike_thickness: px(1.0),
        };
        for column in [0.0, 1.0, 5.0] {
            let cell = point(px(7.0 * column), px(34.0));
            let at = text_origin(&line, cell, metrics);
            assert!(
                f32::from(at.x - cell.x - metrics.glyph_x).abs() < 1e-4,
                "column {column} at {scale}x: {:?}",
                at.x
            );
            if cfg!(target_os = "macos") {
                let placed = quarter(f32::from(at.x) * scale) - quarter(f32::from(cell.x) * scale);
                assert_eq!(placed, device, "column {column} at {scale}x");
            } else {
                assert_eq!(
                    at.x, cell.x,
                    "FreeType keeps glyphs on a cell narrower than the face"
                );
            }
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn fallback_symbols_fit_their_terminal_cells_pixels() {
    use crate::terminal::*;
    use std::borrow::Cow;

    struct Symbols;
    impl Render for Symbols {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().bg(rgb(0x000000)).child(
                canvas(
                    |_, _, _| {},
                    |_, _, window, cx| {
                        let cell = cell_size(window);
                        for (y, text) in ["🕹", "🖥", "🌡", "🕹\u{fe0f}", "🖥\u{fe0f}", "🌡\u{fe0f}", "M"]
                            .iter()
                            .enumerate()
                        {
                            let wide = text.contains('\u{fe0f}');
                            let mut row = vec![vt::Cell {
                                text: text.to_string(),
                                wide,
                                fg: vt::Rgb(255, 0, 0),
                                ..Default::default()
                            }];
                            if wide {
                                row.push(vt::Cell::default());
                            }
                            row.push(vt::Cell {
                                text: "a".into(),
                                fg: vt::Rgb(255, 255, 255),
                                ..Default::default()
                            });
                            for op in row_ops(&row, cell, None, window) {
                                if let RowOp::Text { x, line } = op {
                                    line.paint(
                                        point(
                                            px(4.) + cell.width * x as f32,
                                            cell.height * y as f32,
                                        ),
                                        cell.height,
                                        TextAlign::Left,
                                        None,
                                        window,
                                        cx,
                                    )
                                    .unwrap();
                                }
                            }
                        }
                    },
                )
                .size_full(),
            )
        }
    }

    let platform = Arc::new(gpui_wgpu::CosmicTextSystem::new_without_system_fonts(
        crate::workspace::settings::DEFAULT_FONT,
    ));
    let system = TextSystem::new(platform.clone());
    system
        .add_fonts(vec![
            Cow::Borrowed(include_bytes!(
                "../../../../assets/fonts/JetBrainsMono-Variable.ttf"
            )),
            Cow::Borrowed(include_bytes!(
                "../../../../vendor/ghostty/src/font/res/NotoEmoji-Regular.ttf"
            )),
        ])
        .unwrap();
    let mut cx = HeadlessAppContext::with_platform(
        platform,
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let original = crate::workspace::settings::get();
    let mut settings = (*original).clone();
    settings.font_family = crate::workspace::settings::DEFAULT_FONT.into();
    settings.font_size = 24.;
    crate::workspace::settings::set(settings);
    let window = cx
        .open_window(size(px(120.), px(280.)), |_, cx| cx.new(|_| Symbols))
        .unwrap();
    cx.update_window(window.into(), |_, window, cx| {
        let _ = window.draw(cx);
        let image = window.render_to_image().unwrap();
        let row: Vec<_> = ["a", "🕹", "a", "🖥", "a", "🌡", "a"]
            .into_iter()
            .map(|text| vt::Cell {
                text: text.into(),
                ..Default::default()
            })
            .collect();
        let ops = row_ops(&row, cell_size(window), None, window);
        let text: Vec<_> = ops
            .iter()
            .filter_map(|op| match op {
                RowOp::Text { x, line } => Some((*x, line.font_size)),
                _ => None,
            })
            .collect();
        assert_eq!(
            text.len(),
            7,
            "oversized fallback must break a same-style run"
        );
        for (x, size) in text {
            if x % 2 == 0 {
                assert_eq!(size, px(24.));
            } else {
                assert!(size < px(24.));
            }
        }
        for text in ["🕹\u{fe0f}", "🖥\u{fe0f}", "🌡\u{fe0f}"] {
            let row = [vt::Cell {
                text: text.into(),
                wide: true,
                ..Default::default()
            }];
            for op in row_ops(&row, cell_size(window), None, window) {
                if let RowOp::Text { line, .. } = op {
                    assert_eq!(line.font_size, px(24.));
                }
            }
        }
        if let Ok(path) = std::env::var("HERDR_SYMBOL_PIXELS") {
            image.save(path).unwrap();
        }
        let scale = window.scale_factor();
        let cell = cell_size(window);
        for (y, slots) in [1, 1, 1, 2, 2, 2, 1].into_iter().enumerate() {
            let mut inside = 0;
            let mut outside = 0;
            for (x, py, pixel) in image.enumerate_pixels() {
                let logical_y = py as f32 / scale;
                if logical_y < f32::from(cell.height) * y as f32
                    || logical_y >= f32::from(cell.height) * (y + 1) as f32
                {
                    continue;
                }
                if pixel[0] > 80 && pixel[1] < 20 && pixel[2] < 20 {
                    if x as f32 / scale < 4. + f32::from(cell.width) * slots as f32 {
                        inside += 1;
                    } else {
                        outside += 1;
                    }
                }
            }
            println!("symbol row {y}: inside={inside}, overflow={outside}");
            assert!(inside > 10, "fixture must draw row {y}");
            assert_eq!(outside, 0, "row {y} glyph must fit its {slots} cell(s)");
        }
    })
    .unwrap();
    crate::workspace::settings::set((*original).clone());
}

#[test]
fn adjusted_cell_width_rounds_half_pixels_like_ghostty() {
    for (width, multiplier, expected) in [
        (10.0, 0.95, 10.0),
        (14.0, 0.95, 13.0),
        (16.0, 0.95, 15.0),
        (10.0, 1.05, 11.0),
        (30.0, 1.05, 32.0),
        (50.0, 1.05, 53.0),
        (50.0, 1.15, 57.0),
        (45.0, 1.3, 59.0),
        (8.0, 1.0, 8.0),
    ] {
        assert_eq!(
            crate::terminal::render::fonts::adjusted_cell_width(width, multiplier),
            expected,
            "{width} x {multiplier}"
        );
    }
}

#[test]
fn adjusted_rows_split_odd_pixels_like_ghostty() {
    assert_eq!(
        crate::terminal::render::fonts::adjusted_cell_height(20.0, 20.0, 0.1, 1.3),
        (26.0, 3.0)
    );
    assert_eq!(
        crate::terminal::render::fonts::adjusted_cell_height(21.0, 21.0, 0.1, 2.0),
        (42.0, 11.0)
    );
    assert_eq!(
        crate::terminal::render::fonts::adjusted_cell_height(21.0, 21.0, -0.1, 2.0),
        (42.0, 10.0)
    );
    assert_eq!(
        crate::terminal::render::fonts::adjusted_cell_height(21.0, 21.0, 0.1, 0.8),
        (17.0, -2.0)
    );
}
