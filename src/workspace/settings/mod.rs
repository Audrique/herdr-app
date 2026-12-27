//! Compose live settings once from the active layout and saved preferences.
mod file;
mod palette;
mod preferences;
#[cfg(test)]
mod tests;
mod typography;

pub(crate) use file::{
    clear_wsl, copy_layout_options, create_defaults, load_connection_choices, load_person, path,
    remember_core, saved_layout_names,
};
pub(crate) use palette::{THEME, color, color_or_literal, parse_rgba, theme, try_color};
pub(crate) use preferences::{NotificationDelivery, Person};
use preferences::{OptionAsAlt, Sounds};
use serde::Serialize;
use std::{cell::RefCell, rc::Rc};
pub(crate) use typography::{
    BUNDLED_FONTS, DEFAULT_FONT, SYMBOLS_FONT, SYMBOLS_FONT_FILE, first_zoom, font_size,
    fonts_added, load_home_fonts, note_fonts, terminal_font, ui_font_size, z, zoom,
};

/// Effective settings published to the running window and its mods.
#[derive(Clone, Debug, PartialEq, Serialize)]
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
    pub theme: &'static str,
    pub dark: bool,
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

impl Default for Settings {
    fn default() -> Self {
        Self::compose(&Person::default(), &crate::layout::Look::default())
    }
}

impl Settings {
    pub fn compose(person: &Person, look: &crate::layout::Look) -> Self {
        Self {
            font_family: look
                .font
                .as_deref()
                .or(person.font.as_deref())
                .unwrap_or(DEFAULT_FONT)
                .into(),
            font_size: look.font_size.or(person.font_size).unwrap_or(14.0),
            font_weight: look.font_weight.or(person.font_weight).unwrap_or(500),
            font_weight_bold: look
                .font_weight_bold
                .or(person.font_weight_bold)
                .unwrap_or(700),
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
                .as_deref()
                .or(person.ui_font.as_deref())
                .unwrap_or("Geist")
                .into(),
            ui_font_size: 13.0,
            zoom: person.zoom,
            theme: THEME,
            dark: true,
            pane_scrollbars: person.pane_scrollbars,
            terminal_padding: look.terminal_padding.unwrap_or([10.0, 6.0]),
            terminal_opacity: look.terminal_opacity.unwrap_or(1.0).clamp(0.0, 1.0),
            sounds: person.sounds.clone(),
            clipboard_write: person.clipboard_write,
            copy_on_select: person.copy_on_select,
            minimum_contrast: person.minimum_contrast,
            option_as_alt: person.option_as_alt,
            wsl: crate::platform::wsl::active().map(str::to_owned),
        }
    }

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

thread_local! {
    static CURRENT: RefCell<Rc<Settings>> = RefCell::default();
}

const ZOOM_MIN: f32 = 0.5;
const ZOOM_MAX: f32 = 3.0;

pub fn get() -> Rc<Settings> {
    CURRENT.with_borrow(Rc::clone)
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
    CURRENT.with_borrow_mut(|current| {
        if **current == s {
            return false;
        }
        herdr_shell::set_pixel_scale(s.zoom);
        *current = Rc::new(s);
        true
    })
}
