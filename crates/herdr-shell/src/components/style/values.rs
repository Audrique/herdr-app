//! Unitless lengths are pixels except on line_height, which uses a multiplier.
use crate::runtime::{
    error::{Result, ShellError},
    value::{Bridged, scaled_px},
};
use gpui::{AbsoluteLength, DefiniteLength, FontWeight, Hsla, Length, relative, rems};

fn finite(value: f32, method: &str) -> Result<f32> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(ShellError::runtime(format!(
            "`{method}` expects a finite number in the native range"
        )))
    }
}

pub(super) fn number(value: &Bridged, method: &str) -> Result<f32> {
    finite(value.as_f32()?, method)
}

pub(super) fn color(value: &Bridged, _: &str) -> Result<Hsla> {
    value.as_color()
}

pub(super) fn font_family(value: &Bridged, _: &str) -> Result<String> {
    value.as_str().map(str::to_owned)
}

pub(super) fn font_weight(value: &Bridged, method: &str) -> Result<FontWeight> {
    let value = value.as_f32()?;
    if (100. ..=900.).contains(&value) {
        Ok(FontWeight(value))
    } else {
        Err(ShellError::runtime(format!(
            "`{method}` expects a finite number between 100 and 900; got {value}"
        )))
    }
}

pub(super) fn length(value: &Bridged, method: &str) -> Result<Length> {
    let pixels = |amount: f32| {
        let px = scaled_px(amount);
        finite(px.into(), method)?;
        Ok(Length::Definite(px.into()))
    };
    let Bridged::Str(text) = value else {
        return pixels(value.as_f32()?);
    };
    let text = text.trim();
    let parse = |s: &str| {
        let value = s.trim().parse::<f32>().map_err(|_| {
            ShellError::runtime(format!(
                "`{method}` could not read a number in the length \"{text}\""
            ))
        })?;
        finite(value, method)
    };
    if text == "auto" {
        Ok(Length::Auto)
    } else if let Some(s) = text.strip_suffix('%') {
        Ok(Length::Definite(relative(parse(s)? / 100.)))
    } else if let Some(s) = text.strip_suffix("rem") {
        Ok(Length::Definite(rems(parse(s)?).into()))
    } else if let Some(s) = text.strip_suffix("px") {
        pixels(parse(s)?)
    } else {
        Err(ShellError::runtime(format!(
            "`{method}` expects a length: a number of pixels, or a string like \"50%\", \"12px\", \"1rem\" or \"auto\"; got \"{text}\""
        )))
    }
}

pub(super) fn line_height(value: &Bridged, method: &str) -> Result<DefiniteLength> {
    match value {
        Bridged::Number(_) => Ok(relative(number(value, method)?)),
        _ => definite(value, method),
    }
}

pub(super) fn definite(value: &Bridged, method: &str) -> Result<DefiniteLength> {
    match length(value, method)? {
        Length::Definite(size) => Ok(size),
        Length::Auto => Err(ShellError::runtime(format!(
            "`{method}` expects a definite length; \"auto\" is not allowed here"
        ))),
    }
}

pub(super) fn absolute(value: &Bridged, method: &str) -> Result<AbsoluteLength> {
    match length(value, method)? {
        Length::Definite(DefiniteLength::Absolute(size)) => Ok(size),
        _ => Err(ShellError::runtime(format!(
            "`{method}` expects an absolute length such as 8 or \"0.5rem\"; percentages and \"auto\" are not allowed here"
        ))),
    }
}
