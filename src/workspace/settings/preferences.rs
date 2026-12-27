//! On-disk preferences. Layout overrides apply only when composing live settings.
use crate::platform::sound::Sound;
use serde::{Deserialize, Serialize};
/// settings.json: preferences used where a layout leaves its look unset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    /// How big the whole app is drawn (1 = as designed).
    pub zoom: f32,
    pub sounds: Sounds,
    #[serde(skip_serializing_if = "NotificationDelivery::is_in_app")]
    pub notifications: NotificationDelivery,
    /// The herdr-core to use, when it is outside the default search paths.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub core: Option<String>,
    /// Windows only: the WSL distribution that runs "This computer".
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

/// Optional sound files can be absolute or relative to the app directory.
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

impl Sounds {
    pub(crate) fn play(&self, name: &str) {
        let resolve = |path: &str| crate::workspace::app_dir().join(path);
        let configured =
            |file: &Option<String>| file.as_deref().filter(|p| !p.is_empty()).map(resolve);
        match name {
            "done" => Sound::Done(configured(&self.done)),
            "blocked" => Sound::Blocked(configured(&self.blocked)),
            path => Sound::File(resolve(path)),
        }
        .play();
    }
}
