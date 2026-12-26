use crate::terminal::render::padding::padding_background;

#[test]
fn alternate_screen_padding_ignores_short_highlights_and_preserves_bands() {
    use crate::terminal::*;
    use GridEdge::*;
    let mut vt = Vt::new(12, 10);
    let base = Rgb(24, 87, 149);
    let band = Rgb(65, 43, 21);
    let full = [
        (Top, 0..12, hsla(base)),
        (Bottom, 0..12, hsla(base)),
        (Left, 0..10, hsla(base)),
        (Right, 0..10, hsla(base)),
    ];
    let runs = |vt: &mut Vt| {
        let frame = vt.frame();
        let mut runs = Vec::new();
        if frame.alt_screen {
            padding_runs(
                &frame,
                padding_background(&frame, None).flatten(),
                |edge, cells, color| runs.push((edge, cells, color)),
            );
        }
        runs
    };
    assert!(runs(&mut vt).is_empty());

    vt.write(b"\x1b[?1049h");
    let fill = |vt: &mut Vt| {
        for row in 1..=10 {
            vt.write(format!("\x1b[{row};1H\x1b[48;2;24;87;149m\x1b[2K").as_bytes());
        }
        vt.write(b"\x1b[0m");
    };
    for (row, col) in [(1, 1), (4, 1), (7, 1), (5, 12), (1, 8), (10, 8)] {
        fill(&mut vt);
        vt.write(format!("\x1b[{row};{col}H\x1b[38;2;65;43;21;7m \x1b[0m").as_bytes());
        assert_eq!(runs(&mut vt), full);
    }
    vt.write(b"\x1b[1;5H\x1b[48;2;65;43;21m   \x1b[0m");
    assert_eq!(runs(&mut vt), full);
    vt.select_at(Some(vt::CellPosition { row: 0, col: 0 }), None, "cell")
        .unwrap();
    assert!(vt.frame().rows[0][0].selection_bg.is_some());
    assert_eq!(runs(&mut vt), full);

    fill(&mut vt);
    vt.write(b"\x1b[10;1H\x1b[48;2;65;43;21m\x1b[2K\x1b[0m");
    assert_eq!(
        runs(&mut vt),
        [
            (Top, 0..12, hsla(base)),
            (Bottom, 0..12, hsla(band)),
            (Left, 0..9, hsla(base)),
            (Left, 9..10, hsla(band)),
            (Right, 0..9, hsla(base)),
            (Right, 9..10, hsla(band)),
        ]
    );
    vt.write(b"\x1b[?1049l");
    assert!(runs(&mut vt).is_empty());
}

#[test]
fn the_base_color_stays_through_small_changes_in_coverage() {
    use crate::terminal::*;
    let mut vt = Vt::new(10, 10);
    let blue = Some(Rgb(24, 87, 149));
    vt.write(b"\x1b[?1049h");
    for row in 1..=7 {
        vt.write(format!("\x1b[{row};1H\x1b[48;2;24;87;149m\x1b[2K").as_bytes());
    }
    let mut base = padding_background(&vt.frame(), None);
    assert_eq!(base, None);
    vt.write(b"\x1b[8;1H\x1b[48;2;24;87;149m\x1b[2K");
    base = padding_background(&vt.frame(), base);
    assert_eq!(base, Some(blue));
    for _ in 0..3 {
        vt.write(b"\x1b[8;1H\x1b[49m\x1b[2K");
        base = padding_background(&vt.frame(), base);
        assert_eq!(base, Some(blue));
        vt.write(b"\x1b[8;1H\x1b[48;2;24;87;149m\x1b[2K");
        base = padding_background(&vt.frame(), base);
        assert_eq!(base, Some(blue));
    }
    vt.write(b"\x1b[7;1H\x1b[49m\x1b[2K\x1b[8;1H\x1b[2K");
    base = padding_background(&vt.frame(), base);
    assert_eq!(base, None);
    vt.write(b"\x1b[7;1H\x1b[48;2;24;87;149m\x1b[2K");
    assert_eq!(padding_background(&vt.frame(), base), None);
}

#[test]
fn periodic_scrolling_rows_keep_the_majority_background() {
    use crate::terminal::*;
    let mut vt = Vt::new(100, 80);
    vt.write(b"\x1b[?1049h");
    let draw_row = |vt: &mut Vt, row, logical_row| {
        let sgr = if logical_row % 5 == 3 {
            "173;55;79"
        } else {
            "24;87;149"
        };
        vt.write(format!("\x1b[{row};1H\x1b[48;2;{sgr}m\x1b[2K").as_bytes());
    };
    for row in 1..=80 {
        draw_row(&mut vt, row, row);
    }
    let blue = Some(Some(Rgb(24, 87, 149)));
    assert_eq!(padding_background(&vt.frame(), None), blue);
    for offset in 1..=5 {
        vt.write(b"\x1b[1S");
        draw_row(&mut vt, 80, 80 + offset);
        assert_eq!(padding_background(&vt.frame(), blue), blue);
        assert_eq!(padding_background(&vt.frame(), None), blue);
    }
}

#[test]
fn a_centered_popup_keeps_the_color_around_it() {
    use crate::terminal::*;
    let mut vt = Vt::new(100, 40);
    vt.write(b"\x1b[?1049h\x1b[48;2;24;87;149m\x1b[2J");
    let blue = Some(Some(Rgb(24, 87, 149)));
    let base = padding_background(&vt.frame(), None);
    assert_eq!(base, blue);
    let popup = " ".repeat(90);
    for row in 4..=37 {
        vt.write(format!("\x1b[{row};6H\x1b[48;2;173;55;79m{popup}").as_bytes());
    }
    let frame = vt.frame();
    assert_eq!(padding_background(&frame, None), None);
    assert_eq!(padding_background(&frame, base), blue);
}

#[test]
fn a_tab_line_continues_around_short_accents_and_into_the_corner() {
    use crate::terminal::*;
    use GridEdge::*;
    let mut vt = Vt::new(14, 8);
    vt.write(b"\x1b[?1049h\x1b[48;2;24;87;149m\x1b[2J\x1b[1;1H\x1b[48;2;173;55;79m\x1b[2K");
    vt.write(b"\x1b[1;7H\x1b[48;2;232;174;59m \x1b[1;14H\x1b[48;2;232;174;59mX");
    let frame = vt.frame();
    let blue = Rgb(24, 87, 149);
    let pink = hsla(Rgb(173, 55, 79));
    let mut runs = Vec::new();
    padding_runs(&frame, Some(blue), |edge, cells, color| {
        runs.push((edge, cells, color))
    });
    assert_eq!(
        runs,
        [
            (Top, 0..14, pink),
            (Bottom, 0..14, hsla(blue)),
            (Left, 0..1, pink),
            (Left, 1..8, hsla(blue)),
            (Right, 0..1, pink),
            (Right, 1..8, hsla(blue)),
        ]
    );
}

#[test]
fn a_mixed_screen_keeps_the_default_background() {
    use crate::terminal::*;
    let mut vt = Vt::new(8, 6);
    vt.write(b"\x1b[?1049h\x1b[1;1H\x1b[42m\x1b[2K\x1b[6;1H\x1b[41m\x1b[2K\x1b[0m");
    let frame = vt.frame();
    assert_eq!(padding_background(&frame, None), None);
    let mut runs = Vec::new();
    padding_runs(&frame, None, |edge, cells, color| {
        runs.push((edge, cells, color))
    });
    assert_eq!(
        runs,
        [
            (GridEdge::Top, 0..8, hsla(vt::theme().palette16[2])),
            (GridEdge::Bottom, 0..8, hsla(vt::theme().palette16[1])),
            (GridEdge::Left, 0..1, hsla(vt::theme().palette16[2])),
            (GridEdge::Left, 5..6, hsla(vt::theme().palette16[1])),
            (GridEdge::Right, 0..1, hsla(vt::theme().palette16[2])),
            (GridEdge::Right, 5..6, hsla(vt::theme().palette16[1])),
        ]
    );
}

use crate::terminal::{
    hsla,
    render::padding::{GridEdge, padding_runs},
    vt,
    vt::Rgb,
};
use GridEdge::*;
use std::rc::Rc;

type Color = Option<Rgb>;
type Screen = Vec<Vec<Color>>;

const BASE: Color = Some(Rgb(24, 87, 149));
const RED: Color = Some(Rgb(173, 55, 79));
const PURPLE: Color = Some(Rgb(105, 34, 135));
const GREEN: Color = Some(Rgb(23, 137, 92));
const YELLOW: Color = Some(Rgb(232, 174, 59));

const EDGES: [GridEdge; 4] = [Top, Bottom, Left, Right];

fn strips(screen: &Screen, base: Color) -> [Vec<Color>; 4] {
    let frame = vt::Frame {
        rows: screen
            .iter()
            .map(|row| {
                Rc::new(
                    row.iter()
                        .map(|&bg| vt::Cell {
                            bg,
                            ..Default::default()
                        })
                        .collect(),
                )
            })
            .collect(),
        cursor: None,
        cursor_cell: None,
        bg: vt::theme().bg,
        alt_screen: true,
        search_spans: Default::default(),
    };
    let (w, h) = (screen[0].len(), screen.len());
    let mut colors = [vec![None; w], vec![None; w], vec![None; h], vec![None; h]];
    padding_runs(&frame, base, |edge, cells, painted| {
        let index = EDGES.iter().position(|&e| e == edge).unwrap();
        let rgb = [BASE, RED, PURPLE, GREEN, YELLOW]
            .into_iter()
            .flatten()
            .find(|&rgb| hsla(rgb) == painted)
            .unwrap();
        colors[index][cells].fill(Some(rgb));
    });
    colors
}

#[test]
fn a_short_pill_at_either_end_of_a_top_or_bottom_bar_has_one_fill() {
    for width in [2, 3] {
        for (row, strip) in [(0, 0), (9, 1)] {
            for start in [0, 20 - width] {
                let mut screen = vec![vec![BASE; 20]; 10];
                screen[row].fill(RED);
                screen[row][start..start + width].fill(YELLOW);
                let actual = strips(&screen, BASE);
                assert_eq!(
                    actual[strip],
                    vec![RED; 20],
                    "row {row}, start {start}, width {width}"
                );
                assert_eq!([actual[2][row], actual[3][row]], [RED; 2]);
            }
        }
    }
}

#[test]
fn a_full_height_sidebar_reaches_its_margin() {
    for (col, side) in [(0, 2), (19, 3)] {
        let mut screen = vec![vec![BASE; 20]; 12];
        for row in &mut screen {
            row[col] = GREEN;
        }
        screen[5][col] = YELLOW;
        let actual = strips(&screen, BASE);
        assert_eq!(actual[side], vec![GREEN; 12]);
        assert_eq!(actual[0], vec![BASE; 20]);
        assert_eq!(actual[1], vec![BASE; 20]);
    }
}

#[test]
fn a_full_width_bar_reaches_the_margin_beside_a_sidebar() {
    for (row, strip) in [(0, 0), (11, 1)] {
        for (col, side) in [(0, 2), (19, 3)] {
            let mut screen = vec![vec![BASE; 20]; 12];
            for cells in &mut screen {
                cells[col] = GREEN;
            }
            screen[row].fill(RED);

            let mut expected_side = vec![GREEN; 12];
            expected_side[row] = RED;
            let actual = strips(&screen, BASE);
            assert_eq!(actual[strip], vec![RED; 20]);
            assert_eq!(actual[side], expected_side, "row {row}, column {col}");
        }
    }
}

#[test]
fn gaps_and_adjacent_accents_keep_edge_highlights_inside_the_grid() {
    let mut screen = vec![vec![BASE; 20]; 12];
    let gapped_edges = [BASE, None].map(|gap| {
        screen[0].fill(RED);
        screen[0][5] = gap;
        screen[0][12] = gap;
        let [top, ..] = strips(&screen, BASE);
        top
    });
    assert_eq!(gapped_edges, [vec![BASE; 20], vec![BASE; 20]]);

    screen[0].fill(RED);
    screen[0][8..10].fill(YELLOW);
    screen[0][10..12].fill(GREEN);
    assert_eq!(strips(&screen, BASE)[0], vec![BASE; 20], "adjacent accents");
}

#[test]
fn isolated_highlights_stay_inside_the_grid() {
    for base in [None, BASE] {
        let mut screen = vec![vec![base; 30]; 12];
        screen[0][..8].fill(PURPLE);
        screen[0][9..15].fill(GREEN);
        screen[0][16..22].fill(GREEN);
        screen[0][23..].fill(RED);
        screen[4][..4].fill(RED);
        screen[7][26..].fill(RED);
        screen[11][4..14].fill(YELLOW);
        assert_eq!(
            strips(&screen, base),
            [
                vec![base; 30],
                vec![base; 30],
                vec![base; 12],
                vec![base; 12],
            ]
        );
    }
}
