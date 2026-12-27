use crate::terminal::render::fonts::needs_ligatures;
#[cfg(target_os = "linux")]
use crate::terminal::render::paint::paint_grid;
use crate::terminal::render::rows::{RowOp, row_ops};
use crate::terminal::vt::Select;

#[cfg(target_os = "linux")]
#[test]
fn kitty_images_stack_with_cell_backgrounds_and_glyphs_by_z() {
    use crate::terminal::*;
    use base64::Engine as _;

    struct KittyGrid(Rc<RefCell<Grid>>);
    impl Render for KittyGrid {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let grid = self.0.clone();
            canvas(
                |_, _, _| {},
                move |bounds, _, window, cx| {
                    paint_grid(bounds, &grid, false, None, window, cx);
                },
            )
            .size_full()
        }
    }

    let platform = Arc::new(gpui_wgpu::CosmicTextSystem::new_without_system_fonts(
        crate::workspace::settings::DEFAULT_FONT,
    ));
    TextSystem::new(platform.clone())
        .add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!(
            "../../../../assets/fonts/JetBrainsMono-Variable.ttf"
        ))])
        .unwrap();
    let mut cx = HeadlessAppContext::with_platform(
        platform,
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let window = cx.open_window(size(px(160.), px(100.)), |window, cx| {
        let view = cx.new(|cx| TerminalView::attach(crate::core::offline(), "t1".into(), (6, 3), cx));
        let grid = view.read(cx).grid.clone();
        {
            let mut grid = grid.borrow_mut();
            grid.fit(6, 3, size(px(9.), px(18.)), window.scale_factor());
            let solid = |rgb: [u8; 3]| base64::engine::general_purpose::STANDARD.encode(rgb.repeat(16));
            let blue = solid([0, 0, 255]);
            let green = solid([0, 255, 0]);
            for (id, col, rows, z, payload) in [
                (1, 1, 3, -1073741825, &blue),
                (2, 2, 2, i32::MIN / 2, &blue),
                (3, 3, 3, -1, &blue),
                (4, 3, 2, -2, &green),
                (5, 4, 2, 0, &blue),
            ] {
                grid.vt.write(format!("\x1b[1;{col}H\x1b_Ga=T,f=24,i={id},s=4,v=4,c=1,r={rows},C=1,z={z},q=2;{payload}\x1b\\").as_bytes());
            }
            grid.vt.write("\x1b[?25l\x1b[H\x1b[48;2;255;0;0m    \x1b[2;1H\x1b[38;2;255;255;255m████\x1b[0m\x1b[3;3H\x1b[38;2;255;255;255m▀".as_bytes());
            let mut theme = vt::theme();
            theme.selection_bg = vt::Rgb(255, 255, 0);
            grid.vt.set_theme(theme);
            grid.vt.select_at(Some(vt::CellPosition { row: 2, col: 2 }), None, "cell").unwrap();
        }
        cx.new(|_| KittyGrid(grid))
    }).unwrap();
    cx.update_window(window.into(), |view, window, cx| {
        let _ = window.draw(cx);
        let image = window.render_to_image().unwrap();
        let view = view.downcast::<KittyGrid>().unwrap();
        let grid = view.read(cx).0.borrow();
        let scale = window.scale_factor();
        let pixel = |col: f32, row: f32| {
            let x = f32::from(grid.origin.x + grid.cell.width * (col + 0.5)) * scale;
            let y = f32::from(grid.origin.y + grid.cell.height * (row + 0.5)) * scale;
            image.get_pixel(x as u32, y as u32).0
        };
        let blue = [0, 0, 255, 255];
        let white = [255, 255, 255, 255];
        assert_eq!(
            pixel(0., 0.),
            [255, 0, 0, 255],
            "deep negative image stays below the cell background"
        );
        assert_eq!(
            pixel(0., 2.),
            blue,
            "deep negative image remains visible on the default background"
        );
        assert_eq!(
            pixel(2., 2.25),
            [255, 255, 0, 255],
            "selection stays visible above the image at z=-1"
        );
        assert_eq!(
            pixel(2., 1.75),
            white,
            "selected glyph stays above the selection background"
        );
        assert_eq!(
            pixel(1., 0.),
            blue,
            "the cutoff itself is above the cell background"
        );
        assert_eq!(
            pixel(2., 0.),
            blue,
            "the higher negative z wins over the overlapping image"
        );
        assert_eq!(
            pixel(1., 1.),
            white,
            "glyph stays above the image at the cutoff"
        );
        assert_eq!(pixel(2., 1.), white, "glyph stays above the image at z=-1");
        assert_eq!(
            pixel(3., 0.),
            blue,
            "image at z=0 covers the cell background"
        );
        assert_eq!(pixel(3., 1.), blue, "image at z=0 covers the glyph");
    })
    .unwrap();
}

#[test]
fn ordinary_output_does_not_enable_ligature_shaping() {
    use crate::terminal::*;
    let font = font(crate::workspace::settings::DEFAULT_FONT);
    assert!(!needs_ligatures("hello world 123 www", &font));
    assert!(!needs_ligatures("a=b - c", &font));
    assert!(needs_ligatures("a=>b -> c", &font));
    assert!(needs_ligatures("界=>", &font));
    assert!(needs_ligatures("fi ->", &gpui::font("Fira Code")));
    assert!(needs_ligatures("fi", &gpui::font("Fira Code")));
}

#[gpui::test]
fn unicode_spaces_are_shaped_but_blank_cells_are_skipped(cx: &mut gpui::TestAppContext) {
    use crate::terminal::*;
    let window = cx.add_window(|_, _| gpui::Empty);
    window
        .update(cx, |_, window, _| {
            for (text, wide) in [("\u{3000}", true), ("\u{a0}", false), ("\u{2003}", false)] {
                let row = [
                    vt::Cell {
                        text: text.into(),
                        wide,
                        ..Default::default()
                    },
                    vt::Cell::default(),
                ];
                let ops = row_ops(&row, size(px(8.), px(16.)), None, window);
                let runs: Vec<_> = ops
                    .iter()
                    .filter_map(|op| match op {
                        RowOp::Text { x, line } => Some((*x, line.text.as_ref())),
                        _ => None,
                    })
                    .collect();
                assert_eq!(runs, vec![(0, text)]);
            }
            for text in ["", " ", "   "] {
                for (underline, strike) in [(false, false), (true, false), (false, true)] {
                    let row = [vt::Cell {
                        text: text.into(),
                        underline: underline.then_some(vt::Underline::Single),
                        strike,
                        ..Default::default()
                    }];
                    let ops = row_ops(&row, size(px(8.), px(16.)), None, window);
                    assert_eq!(
                        ops.iter()
                            .filter(|op| matches!(op, RowOp::Text { .. }))
                            .count(),
                        usize::from(underline || strike)
                    );
                }
            }
        })
        .unwrap();
}

#[gpui::test]
fn underlines_and_strikes_follow_the_cells_in_style_and_color(cx: &mut gpui::TestAppContext) {
    use crate::terminal::*;
    use vt::{Rgb, Underline};
    let window = cx.add_window(|_, _| gpui::Empty);
    window
        .update(cx, |_, window, _| {
            let (fg, red, blue) = (Rgb(200, 200, 200), Rgb(255, 0, 0), Rgb(0, 0, 255));
            let cell = |text: &str, underline, underline_color| vt::Cell {
                text: text.into(),
                fg,
                underline,
                underline_color,
                ..Default::default()
            };
            let decorations = |row: &[vt::Cell], window: &mut Window| -> Vec<_> {
                row_ops(row, size(px(8.), px(16.)), None, window)
                    .iter()
                    .filter_map(|op| match op {
                        RowOp::Decoration {
                            from,
                            to,
                            underline,
                            strike,
                        } => Some((*from, *to, *underline, *strike)),
                        _ => None,
                    })
                    .collect()
            };
            // A tab of bufferline.nvim: a blank, a bar (a sprite), text, a wide character and its tail, a powerline icon.
            let mut row: Vec<_> = ["", "\u{258e}", "a", "\u{754c}", "", "\u{e0b0}"]
                .iter()
                .map(|t| cell(t, Some(Underline::Single), Some(red)))
                .collect();
            row[3].wide = true;
            assert_eq!(
                decorations(&row, window),
                vec![(0, 6, Some((Underline::Single, hsla(red))), None)]
            );
            // A run ends where the style or the color changes; plain cells have none.
            let row = [
                cell("a", Some(Underline::Curly), Some(red)),
                cell("b", Some(Underline::Curly), None),
                cell("c", Some(Underline::Dashed), None),
                cell("d", None, None),
                cell("e", Some(Underline::Dashed), None),
            ];
            assert_eq!(
                decorations(&row, window),
                vec![
                    (0, 1, Some((Underline::Curly, hsla(red))), None),
                    (1, 2, Some((Underline::Curly, hsla(fg))), None),
                    (2, 3, Some((Underline::Dashed, hsla(fg))), None),
                    (4, 5, Some((Underline::Dashed, hsla(fg))), None),
                ]
            );
            // Faint dims the underline with the text; a strikethrough is in the text's color.
            let struck = |c: vt::Cell| vt::Cell { strike: true, ..c };
            let faint = vt::Cell {
                faint: true,
                ..struck(cell("a", Some(Underline::Dotted), Some(red)))
            };
            assert_eq!(
                decorations(&[faint], window),
                vec![(
                    0,
                    1,
                    Some((Underline::Dotted, hsla(red).opacity(0.6))),
                    Some(hsla(fg).opacity(0.6))
                )]
            );
            // Another text color joins an underline that has its own color, but not a strikethrough.
            let row = [
                cell("a", Some(Underline::Single), Some(red)),
                vt::Cell {
                    fg: blue,
                    ..cell("b", Some(Underline::Single), Some(red))
                },
            ];
            assert_eq!(
                decorations(&row, window),
                vec![(0, 2, Some((Underline::Single, hsla(red))), None)]
            );
            assert_eq!(decorations(&row.map(struck), window).len(), 2);
        })
        .unwrap();
}

#[gpui::test]
fn ligatures_off_keeps_one_style_run_across_backgrounds(cx: &mut gpui::TestAppContext) {
    use crate::terminal::*;
    let original = crate::workspace::settings::get();
    let mut settings = (*original).clone();
    settings.font_ligatures = false;
    crate::workspace::settings::set(settings);
    let mut row: Vec<_> = "a=>b 42"
        .chars()
        .map(|ch| vt::Cell {
            text: ch.to_string(),
            ..Default::default()
        })
        .collect();
    row[2].bg = Some(vt::Rgb(10, 20, 30));
    let window = cx.add_window(|_, _| gpui::Empty);
    window
        .update(cx, |_, window, _| {
            let ops = row_ops(&row, size(px(8.), px(16.)), None, window);
            let runs: Vec<_> = ops
                .iter()
                .filter_map(|op| match op {
                    RowOp::Text { x, line } => Some((*x, line.text.as_ref())),
                    _ => None,
                })
                .collect();
            assert_eq!(runs, vec![(0, "a=>b 42")]);
        })
        .unwrap();
    crate::workspace::settings::set((*original).clone());
}

#[gpui::test]
fn ligatures_break_at_the_cursor_cell(cx: &mut gpui::TestAppContext) {
    use crate::terminal::*;
    let original = crate::workspace::settings::get();
    let mut settings = (*original).clone();
    settings.font_ligatures = true;
    crate::workspace::settings::set(settings);
    let row: Vec<_> = "a=>b"
        .chars()
        .map(|ch| vt::Cell {
            text: ch.to_string(),
            ..Default::default()
        })
        .collect();
    let window = cx.add_window(|_, _| gpui::Empty);

    window
        .update(cx, |_, window, _| {
            for (cursor, expected) in [
                (None, vec![(0, "a=>b")]),
                (Some(1), vec![(0, "a"), (1, "="), (2, ">b")]),
                (Some(2), vec![(0, "a="), (2, ">"), (3, "b")]),
            ] {
                let ops = row_ops(&row, size(px(8.), px(16.)), cursor, window);
                let runs: Vec<_> = ops
                    .iter()
                    .filter_map(|op| match op {
                        RowOp::Text { x, line } => Some((*x, line.text.as_ref())),
                        _ => None,
                    })
                    .collect();
                assert_eq!(runs, expected, "cursor: {cursor:?}");
            }
        })
        .unwrap();
    crate::workspace::settings::set((*original).clone());
}

#[gpui::test]
fn ligatures_break_at_selection_boundaries(cx: &mut gpui::TestAppContext) {
    use crate::terminal::*;
    let original = crate::workspace::settings::get();
    let mut settings = (*original).clone();
    settings.font_ligatures = true;
    crate::workspace::settings::set(settings);
    let mut vt = Vt::new(30, 2);
    vt.write(b"a=>b");
    vt.select(Select::Press, (2, 0), (25., 5.), 10., 60.);
    vt.select(Select::Drag, (3, 0), (30., 5.), 10., 60.);
    vt.select(Select::Release, (3, 0), (30., 5.), 10., 60.);
    assert_eq!(vt.selection_text().as_deref(), Some(">"));
    let window = cx.add_window(|_, _| gpui::Empty);

    window
        .update(cx, |_, window, _| {
            let ops = row_ops(&vt.frame().rows[0], size(px(8.), px(16.)), None, window);
            let runs: Vec<_> = ops
                .iter()
                .filter_map(|op| match op {
                    RowOp::Text { x, line } => Some((*x, line.text.as_ref())),
                    _ => None,
                })
                .collect();
            assert_eq!(runs, vec![(0, "a="), (2, ">"), (3, "b")]);
        })
        .unwrap();
    crate::workspace::settings::set((*original).clone());
}

#[gpui::test]
fn ligatures_keep_wide_neighbors_in_their_columns(cx: &mut gpui::TestAppContext) {
    use crate::terminal::*;
    let original = crate::workspace::settings::get();
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut vt = Vt::new(30, 2);
    vt.write("界->😀=>中!=x".as_bytes());
    window
        .update(cx, |_, window, _| {
            for (font_size, zoom) in [(10.0, 1.0), (18.0, 1.5), (24.0, 2.0)] {
                let mut settings = (*original).clone();
                settings.font_ligatures = true;
                settings.font_size = font_size;
                settings.zoom = zoom;
                crate::workspace::settings::set(settings);
                let ops = row_ops(&vt.frame().rows[0], size(px(8.), px(16.)), None, window);
                let runs: Vec<_> = ops
                    .iter()
                    .filter_map(|op| match op {
                        RowOp::Text { x, line } => Some((*x, line.text.as_ref())),
                        _ => None,
                    })
                    .collect();
                assert_eq!(
                    runs,
                    vec![
                        (0, "界"),
                        (2, "->"),
                        (4, "😀"),
                        (6, "=>"),
                        (8, "中"),
                        (10, "!=x")
                    ]
                );
            }
        })
        .unwrap();
    crate::workspace::settings::set((*original).clone());
}

#[gpui::test]
fn missing_icons_render_as_text_at_every_position(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| gpui::Empty);
    window
        .update(cx, |_, window, _| {
            for missing in ['\u{f557}', '\u{f85a}'] {
                assert!(crate::terminal::render::glyphs::icon_glyph(missing).is_none());
                assert!(crate::terminal::render::glyphs::icon_glyph('\u{f10d}').is_some());
                for (underline, strike) in
                    [(false, false), (true, false), (false, true), (true, true)]
                {
                    for text in [
                        format!("{missing}a\u{f10d}"),
                        format!("\u{f10d}{missing}a"),
                        format!("a\u{f10d}{missing}"),
                    ] {
                        let row: Vec<_> = text
                            .chars()
                            .map(|c| crate::terminal::vt::Cell {
                                text: c.to_string(),
                                underline: underline
                                    .then_some(crate::terminal::vt::Underline::Single),
                                strike,
                                ..Default::default()
                            })
                            .collect();
                        let ops = crate::terminal::render::rows::row_ops(
                            &row,
                            gpui::size(gpui::px(8.0), gpui::px(16.0)),
                            None,
                            window,
                        );
                        let rendered: String = ops
                            .iter()
                            .filter_map(|op| match op {
                                crate::terminal::render::rows::RowOp::Text { line, .. } => {
                                    Some(line.text.as_ref())
                                }
                                _ => None,
                            })
                            .collect();
                        assert!(
                            rendered.contains(missing),
                            "{text:?}, underline={underline}, strike={strike}"
                        );
                        assert!(rendered.contains('\u{f10d}'));
                        assert!(!ops.iter().any(|op| matches!(
                            op,
                            crate::terminal::render::rows::RowOp::Icon { .. }
                        )));
                        let positions: Vec<_> = ops
                            .iter()
                            .filter_map(|op| match op {
                                crate::terminal::render::rows::RowOp::Text { x, line } => {
                                    assert!(!line.text.is_empty());
                                    Some(*x)
                                }
                                crate::terminal::render::rows::RowOp::Icon { x, .. } => Some(*x),
                                _ => None,
                            })
                            .collect();
                        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
                    }
                }
            }
        })
        .unwrap();
}

#[gpui::test]
fn icons_available_in_the_terminal_font_stay_in_one_text_run(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| gpui::Empty);
    window
        .update(cx, |_, window, _| {
            // The test text system supplies every glyph in the requested font.
            for (bold, italic) in [(false, false), (true, false), (false, true)] {
                for text in [
                    "\u{f1c0}\u{f0e7} 99.6%",
                    "\u{f0e4} 54 t/s",
                    "\u{f233} \u{f0e7}",
                ] {
                    let row: Vec<_> = text
                        .chars()
                        .map(|c| crate::terminal::vt::Cell {
                            text: c.to_string(),
                            bold,
                            italic,
                            ..Default::default()
                        })
                        .collect();
                    let ops = crate::terminal::render::rows::row_ops(
                        &row,
                        gpui::size(gpui::px(8.0), gpui::px(16.0)),
                        None,
                        window,
                    );
                    assert_eq!(ops.len(), 1, "{text:?}");
                    let crate::terminal::render::rows::RowOp::Text { x, line } = &ops[0] else {
                        panic!("configured font was bypassed")
                    };
                    assert_eq!(*x, 0);
                    assert_eq!(line.text.as_ref(), text);
                }
            }
        })
        .unwrap();
}

#[gpui::test]
fn private_use_rows_always_advance(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| gpui::Empty);
    window
        .update(cx, |_, window, _| {
            for code in (0xe000..=0xf8ff).chain(0xf0000..=0xf0fff) {
                let text = char::from_u32(code).unwrap().to_string();
                for decorated in [false, true] {
                    let row = [crate::terminal::vt::Cell {
                        text: text.clone(),
                        underline: decorated.then_some(crate::terminal::vt::Underline::Single),
                        strike: decorated,
                        ..Default::default()
                    }];
                    let ops = crate::terminal::render::rows::row_ops(
                        &row,
                        gpui::size(gpui::px(8.0), gpui::px(16.0)),
                        None,
                        window,
                    );
                    assert_eq!(
                        ops.iter()
                            .filter(|op| !matches!(
                                op,
                                crate::terminal::render::rows::RowOp::Decoration { .. }
                            ))
                            .count(),
                        1,
                        "U+{code:X}"
                    );
                    match &ops[0] {
                        crate::terminal::render::rows::RowOp::Text { x, line } => {
                            assert_eq!(*x, 0);
                            assert_eq!(line.text.as_ref(), text);
                        }
                        crate::terminal::render::rows::RowOp::Icon { x, .. } => assert_eq!(*x, 0),
                        crate::terminal::render::rows::RowOp::Sprite {
                            x, text: rendered, ..
                        } => {
                            assert_eq!(*x, 0);
                            assert_eq!(*rendered, text);
                        }
                        _ => panic!("PUA cell was not rendered: U+{code:X}"),
                    }
                }
            }
        })
        .unwrap();
}
