//! Live preferences and the fixed Graphite palette.

use crate::vt::Rgb;
use gpui::{Hsla, Pixels, Rgba, px};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Mutex;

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

/// settings.json: preferences used where a layout leaves its look unset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    /// How big the whole app is drawn (1 = as designed).
    pub zoom: f32,
    pub sounds: Sounds,
    #[serde(skip_serializing_if = "NotificationDelivery::is_in_app")]
    pub notifications: NotificationDelivery,
    /// The herdr-core to use, when it isn't where Herdr looks (core_bin.rs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub core: Option<String>,
    /// Windows only: the WSL distribution that runs "This computer" (wsl.rs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wsl: Option<String>,
    /// Fonts for layouts that don't set their own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    /// The terminals' text weight, 100 to 900.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<u16>,
    /// The terminals' bold text weight, 100 to 900.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_weight_bold: Option<u16>,
    /// Enable programming ligatures in terminal fonts.
    pub font_ligatures: bool,
    /// Reorder right-to-left text in terminal panes.
    pub terminal_rtl: bool,
    /// Cell height multiplier, 0.8..2.
    pub terminal_line_height: f32,
    /// Cell width multiplier, 0.8..2.
    pub terminal_cell_width: f32,
    /// Wheel and trackpad scroll multiplier, 0.1..5.
    pub terminal_scroll_speed: f32,
    /// The panels' font (their sizes follow zoom).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ui_font: Option<String>,
    /// Allow terminal programs (including remote ones) to copy text locally.
    #[serde(skip_serializing_if = "is_true")]
    pub clipboard_write: bool,
    /// Copy a mouse selection to the clipboard when the button is released.
    #[serde(skip_serializing_if = "is_true")]
    pub copy_on_select: bool,
    /// A draggable scroll position thumb at a terminal pane's right edge.
    #[serde(skip_serializing_if = "is_true")]
    pub pane_scrollbars: bool,
    /// Minimum terminal text contrast ratio; 1 leaves program colors unchanged.
    pub minimum_contrast: f32,
    /// macOS Option sends Alt shortcuts, or follows the keyboard layout.
    #[serde(skip_serializing_if = "OptionAsAlt::is_auto")]
    pub option_as_alt: OptionAsAlt,
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    pub layouts: serde_json::Value,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OptionAsAlt {
    #[default]
    Auto,
    Off,
    On,
    Left,
    Right,
}

impl OptionAsAlt {
    fn is_auto(&self) -> bool {
        *self == Self::Auto
    }
}

fn is_true(b: &bool) -> bool {
    *b
}

impl Default for Person {
    fn default() -> Self {
        Person {
            zoom: 1.0,
            sounds: Sounds::default(),
            notifications: NotificationDelivery::default(),
            core: None,
            wsl: None,
            font: None,
            font_size: None,
            font_weight: None,
            font_weight_bold: None,
            font_ligatures: false,
            terminal_rtl: false,
            terminal_line_height: 1.0,
            terminal_cell_width: 1.0,
            terminal_scroll_speed: 1.0,
            ui_font: None,
            clipboard_write: true,
            copy_on_select: true,
            pane_scrollbars: true,
            minimum_contrast: 1.0,
            option_as_alt: OptionAsAlt::Auto,
            layouts: serde_json::Value::Null,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationDelivery {
    #[default]
    InApp,
    System,
}

impl NotificationDelivery {
    fn is_in_app(&self) -> bool {
        *self == Self::InApp
    }
}

/// What the app runs with: the shown layout's look over the defaults, at
/// the person's zoom. Everything reads this one value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub font_family: String,
    pub font_size: f32,
    /// The terminals' text weight.
    pub font_weight: u16,
    /// The terminals' bold text weight.
    pub font_weight_bold: u16,
    pub font_ligatures: bool,
    pub terminal_rtl: bool,
    /// Cell height multiplier, 0.8..2.
    pub terminal_line_height: f32,
    /// Cell width multiplier, 0.8..2.
    pub terminal_cell_width: f32,
    /// Wheel and trackpad scroll multiplier, 0.1..5.
    pub terminal_scroll_speed: f32,
    pub ui_font_family: String,
    pub ui_font_size: f32,
    /// How big the whole app is drawn (1 = as designed).
    pub zoom: f32,
    /// Published compatibility fields. Both appearance names refer to Graphite.
    pub theme: String,
    pub theme_light: String,
    pub theme_dark: String,
    pub dark: bool,
    pub colors: BTreeMap<String, String>,
    /// A draggable scroll position thumb at a terminal pane's right edge.
    pub pane_scrollbars: bool,
    /// Space between a terminal's edge and its text, in px: [x, y].
    pub terminal_padding: [f32; 2],
    /// 0..1: below 1, what's behind a terminal shows through.
    pub terminal_opacity: f32,
    pub clipboard_write: bool,
    pub copy_on_select: bool,
    pub minimum_contrast: f32,
    pub option_as_alt: OptionAsAlt,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wsl: Option<String>,
    pub sounds: Sounds,
}

/// Attention sounds: when an agent needs you, and when one finished while you
/// weren't looking. `done` / `blocked`: an MP3 file instead of the bundled one
/// (absolute, or relative to ~/.config/herdr-app).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sounds {
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
}

impl Default for Sounds {
    fn default() -> Self {
        Sounds {
            enabled: true,
            done: None,
            blocked: None,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            font_family: DEFAULT_FONT.into(),
            font_size: 14.0,
            font_weight: 500,
            font_weight_bold: 700,
            font_ligatures: false,
            terminal_rtl: false,
            terminal_line_height: 1.0,
            terminal_cell_width: 1.0,
            terminal_scroll_speed: 1.0,
            ui_font_family: "Geist".into(),
            ui_font_size: 13.0,
            zoom: 1.0,
            theme: THEME.into(),
            theme_light: THEME.into(),
            theme_dark: THEME.into(),
            dark: true,
            colors: BTreeMap::new(),
            pane_scrollbars: true,
            terminal_padding: [10.0, 6.0],
            terminal_opacity: 1.0,
            clipboard_write: true,
            copy_on_select: true,
            minimum_contrast: 1.0,
            option_as_alt: OptionAsAlt::Auto,
            wsl: crate::wsl::active().map(str::to_owned),
            sounds: Sounds::default(),
        }
    }
}

impl Settings {
    pub fn compose(person: &Person, look: &crate::layout::Look) -> Settings {
        let d = Settings::default();
        Settings {
            // The layout's own, else the person's, else Herdr's.
            font_family: look
                .font
                .clone()
                .or(person.font.clone())
                .unwrap_or(d.font_family),
            font_size: look.font_size.or(person.font_size).unwrap_or(d.font_size),
            font_weight: look
                .font_weight
                .or(person.font_weight)
                .unwrap_or(d.font_weight),
            font_weight_bold: look
                .font_weight_bold
                .or(person.font_weight_bold)
                .unwrap_or(d.font_weight_bold),
            font_ligatures: person.font_ligatures,
            terminal_rtl: person.terminal_rtl,
            terminal_line_height: look
                .terminal_line_height
                .unwrap_or(person.terminal_line_height)
                .clamp(0.8, 2.0),
            terminal_cell_width: look
                .terminal_cell_width
                .unwrap_or(person.terminal_cell_width)
                .clamp(0.8, 2.0),
            terminal_scroll_speed: look
                .terminal_scroll_speed
                .unwrap_or(person.terminal_scroll_speed)
                .clamp(0.1, 5.0),
            ui_font_family: look
                .ui_font
                .clone()
                .or(person.ui_font.clone())
                .unwrap_or(d.ui_font_family),
            ui_font_size: d.ui_font_size,
            zoom: person.zoom,
            theme: d.theme,
            theme_light: d.theme_light,
            theme_dark: d.theme_dark,
            dark: true,
            colors: d.colors,
            pane_scrollbars: person.pane_scrollbars,
            terminal_padding: look.terminal_padding.unwrap_or(d.terminal_padding),
            terminal_opacity: look.terminal_opacity.unwrap_or(1.0).clamp(0.0, 1.0),
            sounds: person.sounds.clone(),
            clipboard_write: person.clipboard_write,
            copy_on_select: person.copy_on_select,
            minimum_contrast: person.minimum_contrast,
            option_as_alt: person.option_as_alt,
            wsl: d.wsl,
        }
    }
}

pub fn parse_hex(s: &str) -> Option<Hsla> {
    let h = s.trim().trim_start_matches('#');
    let v = u32::from_str_radix(h, 16).ok()?;
    let (rgb, a) = match h.len() {
        6 => (v, 255),
        8 => (v >> 8, v & 255),
        _ => return None,
    };
    Some(
        Rgba {
            r: ((rgb >> 16) & 255) as f32 / 255.0,
            g: ((rgb >> 8) & 255) as f32 / 255.0,
            b: (rgb & 255) as f32 / 255.0,
            a: a as f32 / 255.0,
        }
        .into(),
    )
}

pub fn rgb(s: &str) -> Rgb {
    let h = s.trim().trim_start_matches('#');
    let v = u32::from_str_radix(&h[..h.len().min(6)], 16).unwrap_or(0xff00ff);
    Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

impl Settings {
    /// Problems an agent should hear about before the file is applied.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !(1.0..=21.0).contains(&self.minimum_contrast) {
            out.push(format!(
                "minimum_contrast {} is outside 1..21",
                self.minimum_contrast
            ));
        }
        for (key, weight) in [
            ("font_weight", self.font_weight),
            ("font_weight_bold", self.font_weight_bold),
        ] {
            if !(100..=900).contains(&weight) {
                out.push(format!("{key} {weight} is outside 100..900"));
            }
        }
        if !(6.0..=72.0).contains(&self.font_size) {
            out.push(format!("font_size {} is outside 6..72", self.font_size));
        }
        out
    }
}

pub fn path() -> std::path::PathBuf {
    crate::mods::app_dir().join("settings.json")
}

thread_local! {
    static CURRENT: RefCell<(Rc<Settings>, Rc<Theme>)> =
        RefCell::new((Rc::new(Settings::default()), Rc::new(resolve())));
}

const ZOOM_MIN: f32 = 0.5;
const ZOOM_MAX: f32 = 3.0;

pub fn get() -> Rc<Settings> {
    CURRENT.with(|c| c.borrow().0.clone())
}

/// The resolved theme: every color by name.
pub fn theme() -> Rc<Theme> {
    CURRENT.with(|c| c.borrow().1.clone())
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

/// Reads settings.json (writing the defaults if it's missing), or says why it can't be used.
pub fn load_person() -> Result<Person, String> {
    let p = path();
    if !p.exists() {
        let _ = crate::persist::write_atomic(
            &p,
            serde_json::to_string_pretty(&Person::default()).unwrap() + "\n",
        );
    }
    let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
    parse_person(&text)
}

#[derive(Default, Deserialize)]
pub struct ConnectionChoices {
    pub wsl: Option<String>,
    pub core: Option<String>,
}

pub fn load_connection_choices() -> Result<ConnectionChoices, String> {
    let text = std::fs::read_to_string(path()).map_err(|e| e.to_string())?;
    parse_connection_choices(&text)
}

fn parse_connection_choices(text: &str) -> Result<ConnectionChoices, String> {
    let mut choices: ConnectionChoices = serde_json::from_str(text).map_err(|e| e.to_string())?;
    choices.wsl = normalize_wsl(choices.wsl);
    Ok(choices)
}

fn normalize_wsl(wsl: Option<String>) -> Option<String> {
    wsl.map(|d| d.trim().to_owned()).filter(|d| !d.is_empty())
}

fn parse_person(text: &str) -> Result<Person, String> {
    let mut person: Person = serde_json::from_str(text).map_err(|e| e.to_string())?;
    person.wsl = normalize_wsl(person.wsl);
    if !(ZOOM_MIN..=ZOOM_MAX).contains(&person.zoom) {
        return Err(format!(
            "zoom {} is outside {ZOOM_MIN}..{ZOOM_MAX}",
            person.zoom
        ));
    }
    Ok(person)
}

pub fn write_person(person: &Person) -> std::io::Result<()> {
    edit_person_file(&path(), |raw| {
        person_text(person, raw.unwrap_or("{}")).map(Some)
    })
}

pub fn clear_wsl() -> std::io::Result<()> {
    edit_person_file(&path(), |previous| {
        let Some(previous) = previous else {
            return Ok(None);
        };
        let mut raw: serde_json::Map<String, serde_json::Value> = serde_json::from_str(previous)?;
        if raw.remove("wsl").is_none() {
            return Ok(None);
        }
        Ok(Some(serde_json::to_string_pretty(&raw)? + "\n"))
    })
}

pub fn remember_core(core: &str) -> std::io::Result<()> {
    edit_person_file(&path(), |previous| {
        let mut raw = validated_person_map(previous.unwrap_or("{}"))?;
        raw.insert("core".into(), core.into());
        Ok(Some(serde_json::to_string_pretty(&raw)? + "\n"))
    })
}

fn validated_person_map(text: &str) -> std::io::Result<serde_json::Map<String, serde_json::Value>> {
    parse_person(text).map_err(std::io::Error::other)?;
    Ok(serde_json::from_str(text)?)
}

pub fn saved_layout_names(home: &std::path::Path) -> Option<std::collections::BTreeSet<String>> {
    let text = crate::mod_files::read(&home.join("settings.json")).ok()??;
    let settings = validated_person_map(&text).ok()?;
    Some(
        settings
            .get("layouts")
            .and_then(serde_json::Value::as_object)
            .into_iter()
            .flat_map(|layouts| layouts.keys().cloned())
            .collect(),
    )
}

pub fn layout_options_taken(name: &str) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        format!("{name:?} already has layout options in settings.json. Choose another name."),
    )
}

#[derive(Debug)]
pub struct CopyLayoutOptionsError {
    pub error: std::io::Error,
    // None when settings could not be read or validated.
    pub has_choices: Option<bool>,
}

pub fn copy_layout_options(
    home: &std::path::Path,
    from: &str,
    to: &str,
) -> Result<(), CopyLayoutOptionsError> {
    let mut has_choices = None;
    edit_person_file(&home.join("settings.json"), |previous| {
        let Some(previous) = previous else {
            return Ok(None);
        };
        let mut raw = validated_person_map(previous)?;
        let Some(layouts) = raw
            .get_mut("layouts")
            .and_then(serde_json::Value::as_object_mut)
        else {
            return Ok(None);
        };
        if layouts.contains_key(to) {
            return Err(layout_options_taken(to));
        }
        let Some(options) = layouts.get(from).and_then(serde_json::Value::as_object) else {
            return Ok(None);
        };
        has_choices = Some(!options.is_empty());
        layouts.insert(to.into(), serde_json::Value::Object(options.clone()));
        Ok(Some(serde_json::to_string_pretty(&raw)? + "\n"))
    })
    .map_err(|error| CopyLayoutOptionsError { error, has_choices })
}

fn edit_person_file(
    path: &std::path::Path,
    mut edit: impl FnMut(Option<&str>) -> std::io::Result<Option<String>>,
) -> std::io::Result<()> {
    let mut result = Ok(());
    for _ in 0..3 {
        let previous = crate::mod_files::read(path).map_err(std::io::Error::other)?;
        let Some(text) = edit(previous.as_deref())? else {
            return Ok(());
        };
        result = crate::mod_files::write(path, &text, previous.as_deref())
            .map_err(std::io::Error::other);
        if result.is_ok() {
            break;
        }
    }
    result
}

// App look changes keep the latest layout options and mod preferences.
fn person_text(person: &Person, previous: &str) -> std::io::Result<String> {
    let old: Person = serde_json::from_str(previous)?;
    let mut raw: serde_json::Map<String, serde_json::Value> = serde_json::from_str(previous)?;
    if let serde_json::Value::Object(owned) = serde_json::to_value(old)? {
        for key in owned.keys() {
            if key != "layouts" {
                raw.remove(key);
            }
        }
    }
    if let serde_json::Value::Object(mut owned) = serde_json::to_value(person)? {
        owned.remove("layouts");
        raw.extend(owned);
    }
    Ok(serde_json::to_string_pretty(&raw)? + "\n")
}

/// Installs new settings; returns whether anything changed.
pub fn set(s: Settings) -> bool {
    #[cfg(target_os = "macos")]
    gpui_macos::set_option_as_alt(match s.option_as_alt {
        OptionAsAlt::Auto => None,
        OptionAsAlt::Off => Some(gpui_macos::OptionAsAlt::None),
        OptionAsAlt::On => Some(gpui_macos::OptionAsAlt::Both),
        OptionAsAlt::Left => Some(gpui_macos::OptionAsAlt::Left),
        OptionAsAlt::Right => Some(gpui_macos::OptionAsAlt::Right),
    });
    CURRENT.with(|c| {
        if *c.borrow().0 == s {
            return false;
        }
        herdr_shell::set_pixel_scale(s.zoom);
        c.borrow_mut().0 = Rc::new(s);
        true
    })
}

/// The zoom a first start picks: the system's text size (GNOME's large text,
/// Windows' "make text bigger"), a little more on a big screen at 100%
/// (logical px: a scaled screen already draws bigger), in tenths.
pub fn first_zoom(display_width: Option<f32>) -> f32 {
    let text = system_text_scale().clamp(1.0, 2.0);
    let screen = if display_width.is_some_and(|w| w >= 2400.0) {
        1.15
    } else {
        1.0
    };
    ((text * screen * 10.0).round() / 10.0).clamp(ZOOM_MIN, ZOOM_MAX)
}

fn system_text_scale() -> f32 {
    let run = |cmd: &str, args: &[&str]| -> Option<String> {
        let out = crate::spawn::command(cmd)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    };
    if cfg!(windows) {
        // Percent, 100..225, as REG_DWORD hex.
        return run(
            "reg",
            &[
                "query",
                r"HKCU\Software\Microsoft\Accessibility",
                "/v",
                "TextScaleFactor",
            ],
        )
        .and_then(|o| {
            o.split_whitespace()
                .last()
                .and_then(|h| u32::from_str_radix(h.trim_start_matches("0x"), 16).ok())
        })
        .map_or(1.0, |p| p as f32 / 100.0);
    }
    if cfg!(target_os = "linux") {
        return run(
            "gsettings",
            &["get", "org.gnome.desktop.interface", "text-scaling-factor"],
        )
        .and_then(|o| o.trim().parse().ok())
        .unwrap_or(1.0);
    }
    1.0
}

pub fn zoom() -> f32 {
    get().zoom
}

/// A designed size in px, at the current zoom.
pub fn z(v: f32) -> Pixels {
    px(v * zoom())
}

pub fn font_size() -> f32 {
    get().font_size * zoom()
}

pub fn ui_font_size() -> f32 {
    get().ui_font_size * zoom()
}

/// Font families on this machine (the bundled ones and the home's included).
static FONTS: Mutex<Option<std::collections::HashSet<String>>> = Mutex::new(None);

pub fn note_fonts(names: Vec<String>) {
    *FONTS.lock().unwrap() = Some(names.into_iter().map(|n| n.to_lowercase()).collect());
}

/// Font files the home brings: `fonts/` and each mod's `fonts/` (a layout's
/// look travels with its mod, as Herdr 98's does). Loads the ones not loaded
/// yet; true when any was.
pub fn load_home_fonts(cx: &mut gpui::App) -> bool {
    static LOADED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    let home = crate::mods::app_dir();
    let mut dirs = vec![home.join("fonts")];
    dirs.extend(
        std::fs::read_dir(home.join("mods"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path().join("fonts")),
    );
    let mut new = Vec::new();
    let mut loaded = LOADED.lock().unwrap();
    for dir in dirs {
        for path in std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
        {
            let font = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e.to_lowercase().as_str(), "ttf" | "otf" | "ttc"));
            if font
                && !loaded.contains(&path)
                && let Ok(bytes) = std::fs::read(&path)
            {
                new.push(std::borrow::Cow::Owned(bytes));
                loaded.push(path);
            }
        }
    }
    if new.is_empty() {
        return false;
    }
    if let Err(e) = cx.text_system().add_fonts(new) {
        tracing::warn!("fonts in {} not loaded: {e:#}", home.display());
    }
    FONTS_ADDED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    note_fonts(cx.text_system().all_font_names());
    true
}

static FONTS_ADDED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many times fonts were added while running: text shaped before may now
/// fall back to other glyphs.
pub fn fonts_added() -> u64 {
    FONTS_ADDED.load(std::sync::atomic::Ordering::Relaxed)
}

/// The terminal font, or the bundled default when this machine lacks it:
/// the platform's own fallback is proportional and breaks the grid.
pub fn terminal_font() -> String {
    let family = get().font_family.clone();
    match FONTS.lock().unwrap().as_ref() {
        Some(have) if !have.contains(&family.to_lowercase()) => DEFAULT_FONT.into(),
        _ => family,
    }
}

/// Fonts Herdr ships, so the defaults look the same everywhere.
pub const BUNDLED_FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/GeistMono-Variable.ttf"),
    include_bytes!("../assets/fonts/GeistMono-Italic-Variable.ttf"),
    include_bytes!("../assets/fonts/Geist.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Variable.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Italic-Variable.ttf"),
    SYMBOLS_FONT_FILE,
];

/// The symbols font itself: terminals read icons' glyphs from it directly.
pub const SYMBOLS_FONT_FILE: &[u8] = include_bytes!("../assets/fonts/SymbolsNerdFont-Regular.ttf");

/// Nerd Font icons for terminals, under any font (MIT, nerd-fonts).
pub const SYMBOLS_FONT: &str = "Symbols Nerd Font";

/// Terminals' font unless a layout or settings.json picks another.
pub const DEFAULT_FONT: &str = "JetBrains Mono";

#[cfg(test)]
mod tests {
    #[test]
    fn terminal_ligatures_default_off_and_can_be_enabled() {
        use super::*;
        let person: Person = serde_json::from_str("{}").unwrap();
        assert!(!Settings::compose(&person, &crate::layout::Look::default()).font_ligatures);
        assert!(!Settings::default().font_ligatures);
        let person: Person = serde_json::from_str(r#"{"font_ligatures":true}"#).unwrap();
        let saved = serde_json::to_string(&person).unwrap();
        let restored: Person = serde_json::from_str(&saved).unwrap();
        assert!(Settings::compose(&restored, &crate::layout::Look::default()).font_ligatures);
        assert!(serde_json::from_str::<Person>(r#"{"font_ligatures":"yes"}"#).is_err());
    }

    use super::*;

    #[test]
    fn terminal_rtl_defaults_off_and_can_be_enabled() {
        let person: Person = serde_json::from_str("{}").unwrap();
        assert!(!Settings::compose(&person, &crate::layout::Look::default()).terminal_rtl);
        assert!(!Settings::default().terminal_rtl);
        let person: Person = serde_json::from_str(r#"{"terminal_rtl":true}"#).unwrap();
        let saved = serde_json::to_string(&person).unwrap();
        let restored: Person = serde_json::from_str(&saved).unwrap();
        assert!(Settings::compose(&restored, &crate::layout::Look::default()).terminal_rtl);
        assert!(serde_json::from_str::<Person>(r#"{"terminal_rtl":"yes"}"#).is_err());
    }

    #[test]
    fn retired_preferences_cannot_reenable_reporting_or_change_graphite() {
        let raw = r##"{"telemetry":true,"updates":"auto","appearance":"light","theme":"paper","colors":{"background":"#ffffff"},"font":"Local Mono","font_size":18}"##;
        let person = parse_person(raw).unwrap();
        let serialized = serde_json::to_value(&person).unwrap();
        for field in ["telemetry", "updates", "appearance", "theme", "colors"] {
            assert!(serialized.get(field).is_none());
        }
        let prefs = Settings::compose(&person, &crate::layout::Look::default());
        assert_eq!(
            (prefs.font_family.as_str(), prefs.font_size),
            ("Local Mono", 18.0)
        );
        assert!(prefs.dark);
        assert_eq!(prefs.theme, THEME);
        assert_eq!(prefs.theme_light, prefs.theme_dark);
        assert_eq!(resolve()["background"], "#17191d");
    }

    #[test]
    fn retrying_a_settings_edit_preserves_an_intervening_change() {
        let root = crate::test_tmp().join(format!("herdr-settings-cas-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("settings.json");
        std::fs::write(&path, r#"{"zoom":1}"#).unwrap();
        let attempts = std::cell::Cell::new(0);
        edit_person_file(&path, |raw| {
            let mut settings: serde_json::Value = serde_json::from_str(raw.unwrap()).unwrap();
            if attempts.replace(attempts.get() + 1) == 0 {
                std::fs::write(&path, r#"{"zoom":1,"keep":"external edit"}"#).unwrap();
            }
            settings["zoom"] = serde_json::json!(1.5);
            Ok(Some(settings.to_string()))
        })
        .unwrap();
        assert_eq!(attempts.get(), 2);
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            saved,
            serde_json::json!({"zoom":1.5,"keep":"external edit"})
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn zoom_writes_preserve_mod_preferences_and_clear_unset_app_fields() {
        let raw = r#"{"zoom":1,"font":"custom","telemetry":false,"worktrees":{"directory":"~/Developer/worktrees","future":true},"another_mod":{"enabled":true}}"#;
        let mut person: Person = serde_json::from_str(raw).unwrap();
        person.zoom = 1.5;
        person.font = None;
        let mut latest: serde_json::Value = serde_json::from_str(raw).unwrap();
        latest["layouts"] =
            serde_json::json!({"example":{"compact":false,"retired":["untouched"]}});
        let saved: serde_json::Value =
            serde_json::from_str(&person_text(&person, &latest.to_string()).unwrap()).unwrap();
        assert_eq!(saved["layouts"], latest["layouts"]);
        assert_eq!(saved["zoom"], 1.5);
        assert_eq!(
            saved["worktrees"],
            serde_json::json!({"directory":"~/Developer/worktrees","future":true})
        );
        assert_eq!(saved["another_mod"], serde_json::json!({"enabled":true}));
        assert!(saved.get("font").is_none());
        assert_eq!(saved["telemetry"], false); // Unknown legacy settings are left untouched.
        assert_eq!(serde_json::from_value::<Person>(saved).unwrap().zoom, 1.5);
        for broken in ["{", "null", "[]", r#"{"zoom":"big"}"#] {
            assert!(person_text(&person, broken).is_err());
        }
    }

    #[test]
    fn terminal_multipliers_default_inherit_override_and_clamp() {
        let default: Person = serde_json::from_str("{}").unwrap();
        let look = crate::layout::Look::default();
        let s = Settings::compose(&default, &look);
        assert_eq!(
            (s.terminal_line_height, s.terminal_scroll_speed),
            (1.0, 1.0)
        );
        let person: Person =
            serde_json::from_str(r#"{"terminal_line_height":1.3,"terminal_scroll_speed":0.5}"#)
                .unwrap();
        let roundtrip: Person =
            serde_json::from_value(serde_json::to_value(&person).unwrap()).unwrap();
        let s = Settings::compose(&roundtrip, &look);
        assert_eq!(
            (s.terminal_line_height, s.terminal_scroll_speed),
            (1.3, 0.5)
        );
        let look: crate::layout::Look =
            serde_json::from_str(r#"{"terminal_line_height":0.1,"terminal_scroll_speed":10}"#)
                .unwrap();
        let s = Settings::compose(&person, &look);
        assert_eq!(
            (s.terminal_line_height, s.terminal_scroll_speed),
            (0.8, 5.0)
        );
        let person = Person {
            terminal_line_height: 5.0,
            terminal_scroll_speed: 0.0,
            ..default
        };
        let s = Settings::compose(&person, &crate::layout::Look::default());
        assert_eq!(
            (s.terminal_line_height, s.terminal_scroll_speed),
            (2.0, 0.1)
        );
    }

    #[test]
    fn terminal_cell_width_defaults_inherits_overrides_and_clamps() {
        let default: Person = serde_json::from_str("{}").unwrap();
        let none = crate::layout::Look::default();
        assert_eq!(Settings::compose(&default, &none).terminal_cell_width, 1.0);
        let person: Person = serde_json::from_str(r#"{"terminal_cell_width":0.95}"#).unwrap();
        let roundtrip: Person =
            serde_json::from_value(serde_json::to_value(&person).unwrap()).unwrap();
        assert_eq!(
            Settings::compose(&roundtrip, &none).terminal_cell_width,
            0.95
        );
        let look: crate::layout::Look =
            serde_json::from_str(r#"{"terminal_cell_width":1.1}"#).unwrap();
        assert_eq!(Settings::compose(&person, &look).terminal_cell_width, 1.1);
        let look: crate::layout::Look =
            serde_json::from_str(r#"{"terminal_cell_width":0.1}"#).unwrap();
        assert_eq!(Settings::compose(&person, &look).terminal_cell_width, 0.8);
        let person = Person {
            terminal_cell_width: 5.0,
            ..default
        };
        assert_eq!(Settings::compose(&person, &none).terminal_cell_width, 2.0);
    }

    #[test]
    fn declarative_terminal_settings_apply_to_the_main_layout() {
        let main: crate::layout::Node =
            serde_json::from_str(include_str!("../defaults/layouts/main.json")).unwrap();
        let person =
            parse_person(r#"{"font":"Terminal","font_size":19,"ui_font":"Interface"}"#).unwrap();
        let settings = Settings::compose(&person, &main.look);
        assert_eq!(
            (
                settings.font_family.as_str(),
                settings.font_size,
                settings.ui_font_family.as_str()
            ),
            ("Terminal", 19.0, "Interface")
        );
        assert_eq!(settings.terminal_padding, [6.0, 18.0]);
        assert_eq!(
            Settings::compose(&Person::default(), &main.look).font_size,
            14.0
        );
    }

    #[test]
    fn option_as_alt_defaults_to_auto_and_round_trips() {
        let default: Person = serde_json::from_str("{}").unwrap();
        assert_eq!(default.option_as_alt, OptionAsAlt::Auto);
        for (value, expected) in [
            ("auto", OptionAsAlt::Auto),
            ("off", OptionAsAlt::Off),
            ("on", OptionAsAlt::On),
            ("left", OptionAsAlt::Left),
            ("right", OptionAsAlt::Right),
        ] {
            let person: Person =
                serde_json::from_value(serde_json::json!({"option_as_alt": value})).unwrap();
            let settings = Settings::compose(&person, &crate::layout::Look::default());
            assert_eq!(settings.option_as_alt, expected);
            assert_eq!(
                serde_json::to_value(settings).unwrap()["option_as_alt"],
                value
            );
        }
        assert!(
            serde_json::from_value::<Person>(serde_json::json!({"option_as_alt": "invalid"}))
                .is_err()
        );
    }

    #[test]
    fn font_weight_defaults_to_medium_and_validates_the_range() {
        let default: Person = serde_json::from_str("{}").unwrap();
        assert_eq!(
            Settings::compose(&default, &crate::layout::Look::default()).font_weight,
            500
        );
        assert!(
            serde_json::to_value(&default)
                .unwrap()
                .get("font_weight")
                .is_none()
        );
        for weight in [100, 300, 400, 900, 50, 950] {
            let person: Person =
                serde_json::from_value(serde_json::json!({"font_weight": weight})).unwrap();
            let settings = Settings::compose(&person, &crate::layout::Look::default());
            assert_eq!(settings.font_weight, weight);
            assert_eq!(
                settings.problems().is_empty(),
                (100..=900).contains(&weight)
            );
        }
        let look = crate::layout::Look {
            font_weight: Some(300),
            ..Default::default()
        };
        let person = Person {
            font_weight: Some(400),
            ..Person::default()
        };
        assert_eq!(Settings::compose(&person, &look).font_weight, 300);
    }

    #[test]
    fn bold_weight_defaults_to_bold_and_validates_the_range() {
        let default: Person = serde_json::from_str("{}").unwrap();
        assert_eq!(
            Settings::compose(&default, &crate::layout::Look::default()).font_weight_bold,
            700
        );
        assert!(
            serde_json::to_value(&default)
                .unwrap()
                .get("font_weight_bold")
                .is_none()
        );
        for weight in [100, 600, 900, 50, 950] {
            let person: Person =
                serde_json::from_value(serde_json::json!({"font_weight_bold": weight})).unwrap();
            let settings = Settings::compose(&person, &crate::layout::Look::default());
            assert_eq!(settings.font_weight_bold, weight);
            assert_eq!(
                settings.problems().is_empty(),
                (100..=900).contains(&weight)
            );
        }
        let look = crate::layout::Look {
            font_weight_bold: Some(600),
            ..Default::default()
        };
        let person = Person {
            font_weight: Some(300),
            font_weight_bold: Some(500),
            ..Person::default()
        };
        let settings = Settings::compose(&person, &look);
        assert_eq!(
            (settings.font_weight, settings.font_weight_bold),
            (300, 600)
        );
    }

    #[test]
    fn minimum_contrast_defaults_off_and_validates_the_ratio() {
        let default: Person = serde_json::from_str("{}").unwrap();
        assert_eq!(default.minimum_contrast, 1.0);
        assert_eq!(Settings::default().minimum_contrast, 1.0);
        for ratio in [1.0, 1.6, 21.0, 0.0, 21.1] {
            let person: Person =
                serde_json::from_value(serde_json::json!({"minimum_contrast": ratio})).unwrap();
            let settings = Settings::compose(&person, &crate::layout::Look::default());
            assert_eq!(settings.minimum_contrast, ratio);
            assert_eq!(
                serde_json::to_value(person).unwrap()["minimum_contrast"],
                serde_json::json!(ratio)
            );
            assert_eq!(
                settings.problems().is_empty(),
                (1.0..=21.0).contains(&ratio)
            );
        }
    }

    #[test]
    fn program_clipboard_writes_default_on_and_can_be_disabled() {
        let default: Person = serde_json::from_str("{}").unwrap();
        assert!(default.clipboard_write);
        let off: Person = serde_json::from_str(r#"{"clipboard_write":false}"#).unwrap();
        assert!(!Settings::compose(&off, &crate::layout::Look::default()).clipboard_write);
        assert_eq!(serde_json::to_value(off).unwrap()["clipboard_write"], false);
    }

    #[test]
    fn copy_on_select_defaults_on_and_can_be_disabled() {
        let default: Person = serde_json::from_str("{}").unwrap();
        assert!(default.copy_on_select);
        assert!(Settings::default().copy_on_select);
        let off: Person = serde_json::from_str(r#"{"copy_on_select":false}"#).unwrap();
        assert!(!Settings::compose(&off, &crate::layout::Look::default()).copy_on_select);
        assert_eq!(serde_json::to_value(off).unwrap()["copy_on_select"], false);
    }

    /// The guide agents read (written to the home folder) explains every
    /// settings.json key.
    #[test]
    fn the_guide_explains_every_setting() {
        let all = Person {
            core: Some(String::new()),
            wsl: Some(String::new()),
            font: Some(String::new()),
            font_size: Some(1.0),
            font_weight: Some(400),
            font_weight_bold: Some(700),
            ui_font: Some(String::new()),
            clipboard_write: false,
            copy_on_select: false,
            notifications: NotificationDelivery::System,
            layouts: serde_json::json!({"example":{"compact":true}}),
            ..Person::default()
        };
        let keys: Vec<String> = serde_json::to_value(&all)
            .unwrap()
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        let guide = include_str!("../defaults/AGENTS.md");
        let section = guide
            .split("## The person")
            .nth(1)
            .and_then(|s| s.split("\n## ").next())
            .unwrap_or_default();
        let missing: Vec<&String> = keys
            .iter()
            .filter(|k| !section.contains(&format!("`{k}`")))
            .collect();
        assert!(
            missing.is_empty(),
            "defaults/AGENTS.md (## The person) doesn't explain: {missing:?}"
        );
    }

    #[test]
    fn notification_delivery_round_trips_and_defaults_to_in_app() {
        let default = parse_person("{}").unwrap();
        assert_eq!(default.notifications, NotificationDelivery::InApp);
        assert_eq!(
            serde_json::to_value(default).unwrap().get("notifications"),
            None
        );

        let in_app = parse_person(r#"{"notifications":"in_app"}"#).unwrap();
        assert_eq!(in_app.notifications, NotificationDelivery::InApp);
        let system = parse_person(r#"{"notifications":"system"}"#).unwrap();
        assert_eq!(system.notifications, NotificationDelivery::System);
        assert_eq!(
            serde_json::to_value(system).unwrap()["notifications"],
            "system"
        );
    }

    #[test]
    fn invalid_zoom_keeps_connection_choices() {
        let settings = r#"{"wsl":" Ubuntu ","core":"/opt/herdr/hc","zoom":4}"#;
        assert!(
            super::parse_person(settings)
                .unwrap_err()
                .contains("zoom 4")
        );
        let choices = super::parse_connection_choices(settings).unwrap();
        assert_eq!(choices.wsl.as_deref(), Some("Ubuntu"));
        assert_eq!(choices.core.as_deref(), Some("/opt/herdr/hc"));
    }
}
