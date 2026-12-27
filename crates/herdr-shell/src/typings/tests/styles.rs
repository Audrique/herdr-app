use super::base_declarations;
use crate::{components::style, runtime::theme_tokens::COLOR_TOKEN_NAMES};

#[test]
fn a_reflected_style_is_declared_with_no_arguments() {
    let declarations = base_declarations();
    assert!(declarations.contains("\n    items_center<Self extends Element>(this: Self): Self;\n"));
    assert!(declarations.contains("\n    flex_col<Self extends Element>(this: Self): Self;\n"));
    // Reflection misses the macro-generated font weights; the runtime adds
    // them back, and so must the declarations.
    assert!(
        declarations.contains("\n    font_semibold<Self extends Element>(this: Self): Self;\n")
    );
}

#[test]
fn a_parametric_style_is_declared_with_the_type_the_runtime_enforces() {
    let declarations = base_declarations();
    for expected in [
        "    bg<Self extends Element>(this: Self, value: Color): Self;",
        "    border_color<Self extends Element>(this: Self, value: Color): Self;",
        "    w<Self extends Element>(this: Self, value: Length): Self;",
        "    p<Self extends Element>(this: Self, value: DefiniteLength): Self;",
        "    gap<Self extends Element>(this: Self, value: DefiniteLength): Self;",
        "    rounded<Self extends Element>(this: Self, value: AbsoluteLength): Self;",
        "    text_size<Self extends Element>(this: Self, value: AbsoluteLength): Self;",
        "    font_weight<Self extends Element>(this: Self, value: number): Self;",
        "    opacity<Self extends Element>(this: Self, value: number): Self;",
        "    flex_grow<Self extends Element>(this: Self, value: number): Self;",
    ] {
        assert!(declarations.contains(expected), "missing: {expected}");
    }
}

#[test]
fn colors_require_concrete_values_from_the_theme_api() {
    let declarations = base_declarations();
    for name in COLOR_TOKEN_NAMES {
        assert!(
            declarations.contains(&format!("    | \"{name}\"\n")),
            "`{name}` is missing from ColorToken"
        );
    }
    assert!(declarations.contains("export type Color = `#${string}`;"));
    assert!(!declarations.contains("ColorToken | `#${string}`"));
}

#[test]
fn every_style_name_is_a_valid_identifier() {
    for name in style::known_names() {
        let mut chars = name.chars();
        assert!(
            chars
                .next()
                .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "`{name}` cannot be written as a TypeScript member name"
        );
    }
}
