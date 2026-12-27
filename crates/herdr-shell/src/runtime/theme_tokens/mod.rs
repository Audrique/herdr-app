//! A script and its native renderer use the same revision of the active GPUI theme.
mod overrides;
mod palette;

pub(crate) use overrides::ScriptTheme;
pub(crate) use palette::COLOR_TOKEN_NAMES;

use super::scope::with_current_app;
use gpui::{App, Hsla};
use gpui_base::{
    RadiusTokens, SemanticThemeTokens, SpacingTokens, Theme, ThemeAppearance, TypographyTokens,
};
use palette::Palette;
use serde::Serialize;
use std::cell::{OnceCell, RefCell};

thread_local! {
    static CURRENT: RefCell<Current> = RefCell::default();
}

#[derive(Default)]
struct Current {
    tokens: SemanticThemeTokens,
    appearance: ThemeAppearance,
    revision: u32,
    json: OnceCell<String>,
}

pub(crate) fn sync(cx: &App) -> u32 {
    let fallback;
    let active = match cx.try_global::<Theme>() {
        Some(theme) => theme,
        None => {
            fallback = Theme::default();
            &fallback
        }
    };
    CURRENT.with_borrow_mut(|current| {
        if current.appearance != active.appearance || current.tokens != active.tokens {
            current.appearance = active.appearance;
            current.tokens.clone_from(&active.tokens);
            current.revision = current.revision.wrapping_add(1);
            current.json.take();
        }
        current.revision
    })
}

pub(crate) fn revision() -> u32 {
    CURRENT.with_borrow(|theme| theme.revision)
}

pub(crate) fn token_color(name: &str) -> Option<Hsla> {
    // Native replay can run after the script's App scope closes.
    with_current_app(|cx| {
        cx.try_global::<Theme>()
            .map(|theme| palette::resolve(&theme.tokens.colors, name))
    })
    .flatten()
    .unwrap_or_else(|| CURRENT.with_borrow(|theme| palette::resolve(&theme.tokens.colors, name)))
}

pub(crate) fn snapshot_json() -> String {
    CURRENT.with_borrow(|theme| theme.json.get_or_init(|| theme.serialize()).clone())
}

#[derive(Serialize)]
struct Snapshot<'a> {
    #[serde(flatten)]
    direct: &'a Palette,
    colors: &'a Palette,
    spacing: &'a SpacingTokens,
    radius: &'a RadiusTokens,
    typography: &'a TypographyTokens,
    appearance: ThemeAppearance,
    is_dark: bool,
}

impl Current {
    fn serialize(&self) -> String {
        let colors = Palette::from(&self.tokens.colors);
        serde_json::to_string(&Snapshot {
            direct: &colors,
            colors: &colors,
            spacing: &self.tokens.spacing,
            radius: &self.tokens.radius,
            typography: &self.tokens.typography,
            appearance: self.appearance,
            is_dark: self.appearance == ThemeAppearance::Dark,
        })
        .expect("theme fields serialize to JSON")
    }
}
