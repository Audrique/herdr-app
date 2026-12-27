//! Graphite is shared by every layout and window.
use gpui::Hsla;
use std::{collections::BTreeMap, sync::LazyLock};
pub const THEME: &str = "graphite";

fn hex(c: u32) -> String {
    format!("#{c:06x}")
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    [16, 8, 0].iter().fold(0, |acc, s| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        acc | (((x * (1.0 - t) + y * t).round() as u32) << s)
    })
}

/// Every color the app and mods use, resolved. Values are `#rrggbb` or `#rrggbbaa`.
pub type Theme = BTreeMap<String, String>;

/// Graphite colors for the terminal, the window and installed mods.
fn resolve() -> Theme {
    let bg = 0x17191d;
    let fg = 0xeeeeef;
    let ansi = [
        0x45484f, 0xdc8c95, 0xa6bd91, 0xd8be87, 0x96b2d7, 0xb5a2ce, 0x8cbdc3, 0xd2d4d9, 0x818793,
        0xf0a5ad, 0xbad5a2, 0xead2a1, 0xb0cbef, 0xcbb7e6, 0xa4d5db, 0xf0f0f2,
    ];
    let mut t: Theme = [
        ("background", hex(bg)),
        ("terminal_foreground", hex(ansi[7])),
        ("foreground", hex(fg)),
        ("surface", hex(bg)),
        ("canvas", hex(mix(bg, 0, 0.16))),
        ("chrome", hex(mix(bg, 0, 0.32))),
        ("popover", hex(mix(bg, 0xffffff, 0.06))),
        ("raised", hex(mix(bg, 0xffffff, 0.09))),
        ("hover", "#ffffff0e".into()),
        ("selected", "#ffffff17".into()),
        ("border", "#ffffff18".into()),
        ("input", "#ffffff24".into()),
        ("muted", hex(mix(bg, fg, 0.6))),
        ("dim", hex(mix(bg, fg, 0.38))),
        ("accent", hex(ansi[4])),
        ("accent_foreground", hex(bg)),
        ("solid", hex(fg)),
        ("solid_foreground", hex(mix(bg, 0, 0.28))),
        ("ring", hex(mix(bg, fg, 0.7))),
        ("selection", hex(0x394454)),
        ("cursor", hex(ansi[7])),
        ("working", hex(0xe5c07b)),
        ("blocked", hex(0xf0705f)),
        ("done", hex(0x76a8ff)),
        ("idle", hex(mix(bg, fg, 0.38))),
        ("unknown", hex(mix(bg, fg, 0.38))),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    for (i, c) in ansi.iter().enumerate() {
        t.insert(format!("ansi{i}"), hex(*c));
    }
    t
}

pub fn theme() -> &'static Theme {
    static PALETTE: LazyLock<Theme> = LazyLock::new(resolve);
    &PALETTE
}

pub(crate) fn parse_rgba(value: &str) -> Option<u32> {
    let digits = value.trim().trim_start_matches('#');
    let color = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some(color << 8 | 255),
        8 => Some(color),
        _ => None,
    }
}

fn parse_hex(value: &str) -> Option<Hsla> {
    parse_rgba(value).map(|color| gpui::rgba(color).into())
}
const MISSING_COLOR: Hsla = gpui::hsla(0.83, 1.0, 0.5, 1.0);

/// A theme color as GPUI paint (magenta if missing, so mistakes show).
pub fn color(name: &str) -> Hsla {
    theme()
        .get(name)
        .and_then(|v| parse_hex(v))
        .unwrap_or(MISSING_COLOR)
}

/// A theme color name, or a literal `#rrggbb[aa]`.
pub fn color_or_literal(v: &str) -> Hsla {
    try_color(v).unwrap_or(MISSING_COLOR)
}

pub(crate) fn try_color(v: &str) -> Option<Hsla> {
    parse_hex(v).or_else(|| theme().get(v).and_then(|value| parse_hex(value)))
}
