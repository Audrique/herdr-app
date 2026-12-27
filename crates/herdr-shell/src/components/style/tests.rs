use super::*;
use crate::runtime::{error::Result, value::Bridged};
use gpui::{Fill, Hsla, Length, Styled as _, px, relative};

fn apply_param(name: &str, value: Bridged) -> Result<StyleRefinement> {
    let mut style = StyleRefinement::default();
    parameter(name).unwrap().apply(&value, &mut style)?;
    Ok(style)
}

#[test]
fn the_reflection_table_is_populated() {
    // Guards the `gpui-base/inspector` feature: without it this table is
    // empty in release builds and every no-argument style silently stops
    // working. Run this test with `--release` in CI.
    assert!(
        table().reflected.len() > 100,
        "expected hundreds of reflected style methods, got {}",
        table().reflected.len()
    );
}

#[test]
fn a_nullary_name_round_trips_through_its_index() {
    let index = nullary_index("items_center").expect("items_center is a reflected style");
    assert_eq!(nullary_name(index), "items_center");

    let styled = apply_nullary(index, StyleRefinement::default());
    assert_eq!(styled.align_items, Some(gpui::AlignItems::Center));
}

#[test]
fn an_out_of_range_index_is_printable_and_inert() {
    let index = u16::MAX;
    assert_eq!(nullary_name(index), "<unknown style>");
    assert_eq!(
        apply_nullary(index, StyleRefinement::default()),
        StyleRefinement::default()
    );
}

#[test]
fn bg_sets_a_background() {
    let styled = apply_param("bg", Bridged::Str("#ff0000".into())).unwrap();

    let expected: Fill = Hsla::from(gpui::rgba(0xff0000ff)).into();
    assert_eq!(styled.background, Some(expected));
}

#[test]
fn font_weight_sets_gpui_font_weight_and_rejects_out_of_range_values() {
    let styled = apply_param("font_weight", Bridged::Number(600.)).unwrap();
    let expected = StyleRefinement::default().font_weight(gpui::FontWeight(600.));
    assert_eq!(styled, expected);

    for weight in [99., 901.] {
        let error = apply_param("font_weight", Bridged::Number(weight))
            .unwrap_err()
            .to_string();
        assert!(error.contains("between 100 and 900"), "{error}");
    }
}

#[test]
fn a_bare_number_is_pixels_and_a_percent_string_is_relative() {
    let padded = apply_param("p", Bridged::Number(12.)).unwrap();
    assert_eq!(padded.padding.top, Some(px(12.).into()));

    let wide = apply_param("w", Bridged::Str("50%".into())).unwrap();
    assert_eq!(wide.size.width, Some(Length::Definite(relative(0.5))));

    let auto = apply_param("w", Bridged::Str("auto".into())).unwrap();
    assert_eq!(auto.size.width, Some(Length::Auto));
}

#[test]
fn a_wrongly_typed_argument_names_the_expected_type() {
    let error = apply_param("bg", Bridged::Number(1.))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("expected a string"),
        "error should name the expected type, got: {error}"
    );

    let error = apply_param("p", Bridged::Str("auto".into()))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("definite length"),
        "error should explain why `auto` is rejected, got: {error}"
    );
}

#[test]
fn a_close_typo_gets_a_suggestion() {
    assert_eq!(suggest("items_centre"), Some("items_center"));
    assert_eq!(suggest("text_colour"), Some("text_color"));
    assert_eq!(suggest("rounde"), Some("rounded"));
}

#[test]
fn a_name_with_nothing_close_gets_no_suggestion() {
    assert_eq!(suggest("on_click"), None);
    assert_eq!(suggest("completely_unrelated_name"), None);
}

#[test]
fn every_parameter_accepts_a_value_of_its_declared_type() {
    for param in PARAMETERS {
        assert!(
            nullary_index(param.name).is_none(),
            "{} shadows a reflected method",
            param.name
        );
        let value = match param.argument {
            Argument::Length => Bridged::Str("auto".into()),
            Argument::DefiniteLength => Bridged::Str("40%".into()),
            Argument::AbsoluteLength => Bridged::Str("8px".into()),
            Argument::Color => Bridged::Str("#000".into()),
            Argument::String => Bridged::Str("System".into()),
            Argument::Number => Bridged::Number(500.),
        };
        param
            .validate(&value)
            .unwrap_or_else(|e| panic!("{}: {e}", param.name));
    }
}

#[test]
fn known_names_covers_both_halves() {
    let names = known_names();
    assert!(names.contains(&"items_center"));
    assert!(names.contains(&"bg"));
    assert!(names.windows(2).all(|pair| pair[0] <= pair[1]));
}

#[test]
fn edit_distance_counts_single_edits() {
    assert_eq!(edit_distance("", "abc"), 3);
    assert_eq!(edit_distance("abc", "abc"), 0);
    assert_eq!(edit_distance("items_centre", "items_center"), 2);
}
