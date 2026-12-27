//! Validate the requested palette and scale before publishing a theme to GPUI.
use super::palette::Palette;
use gpui::App;
use gpui_base::{RadiusTokens, SpacingTokens, Theme, ThemeAppearance};
use serde::Deserialize;

#[derive(Deserialize)]
pub(crate) struct ScriptTheme {
    appearance: ThemeAppearance,
    tokens: ScriptTokens,
}

#[derive(Deserialize)]
struct ScriptTokens {
    colors: Palette,
    spacing: SpacingTokens,
    radius: RadiusTokens,
    // Scripts may override a single font or size without replacing the rest of the scale.
    #[serde(default)]
    typography: TypographyOverride,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct TypographyOverride {
    sans: Option<String>,
    xs: TextStyleOverride,
    sm: TextStyleOverride,
    md: TextStyleOverride,
    lg: TextStyleOverride,
    xl: TextStyleOverride,
    mono: Option<String>,
    mono_md: TextStyleOverride,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct TextStyleOverride {
    size: Option<f32>,
    line_height: Option<f32>,
    weight: Option<f32>,
}

macro_rules! validate_scale {
    ($scale:ident, $($field:ident),+) => {
        for (name, value) in [$( (stringify!($field), f32::from($scale.$field)) ),+] {
            if !value.is_finite() || value < 0. {
                return Err(format!("theme token `{name}` must be finite and non-negative"));
            }
        }
    };
}

impl ScriptTheme {
    pub(crate) fn apply(self, cx: &mut App) -> Result<(), String> {
        let ScriptTokens {
            colors,
            spacing,
            radius,
            typography,
        } = self.tokens;
        validate_scale!(spacing, xxs, xs, sm, md, lg, xl, xxl);
        validate_scale!(radius, none, sm, md, lg, xl, full);
        let mut tokens = Theme::global(cx).tokens;
        colors.apply(&mut tokens.colors)?;
        tokens.spacing = spacing;
        tokens.radius = radius;
        apply_typography(&mut tokens.typography, &typography)?;
        let base = Theme::global_mut(cx);
        base.appearance = self.appearance;
        base.tokens = tokens;
        super::sync(cx);
        cx.refresh_windows();
        Ok(())
    }
}

fn apply_typography(
    typography: &mut gpui_base::TypographyTokens,
    supplied: &TypographyOverride,
) -> Result<(), String> {
    if let Some(sans) = &supplied.sans {
        typography.sans = sans.clone().into();
    }
    if let Some(mono) = &supplied.mono {
        typography.mono = mono.clone().into();
    }
    for (name, style, token) in [
        ("xs", &supplied.xs, &mut typography.xs),
        ("sm", &supplied.sm, &mut typography.sm),
        ("md", &supplied.md, &mut typography.md),
        ("lg", &supplied.lg, &mut typography.lg),
        ("xl", &supplied.xl, &mut typography.xl),
        ("mono_md", &supplied.mono_md, &mut typography.mono_md),
    ] {
        apply_text_style(name, style, token)?;
    }
    Ok(())
}

fn apply_text_style(
    name: &str,
    supplied: &TextStyleOverride,
    token: &mut gpui_base::TextStyleToken,
) -> Result<(), String> {
    if let Some(size) = supplied.size {
        if !size.is_finite() || size <= 0. {
            return Err(format!("theme typography `{name}.size` must be above zero"));
        }
        token.size = gpui::px(size);
    }
    if let Some(line_height) = supplied.line_height {
        if !line_height.is_finite() || line_height <= 0. {
            return Err(format!(
                "theme typography `{name}.line_height` must be above zero"
            ));
        }
        token.line_height = gpui::px(line_height);
    }
    if let Some(weight) = supplied.weight {
        if !weight.is_finite() || !(1. ..=1000.).contains(&weight) {
            return Err(format!(
                "theme typography `{name}.weight` must be between 1 and 1000"
            ));
        }
        token.weight = gpui::FontWeight(weight);
    }
    Ok(())
}
