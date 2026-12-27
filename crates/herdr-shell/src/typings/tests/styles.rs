use super::base_declarations;
use super::surface::element_methods;
use crate::{
    components::style,
    runtime::theme_tokens::color_token_names,
    typings::styles::{Argument, argument_of, style_methods},
};

/// The element methods that are not style methods, so a test can subtract
/// them from the interface and compare what is left against the style
/// table. Mirrors the names bound in the engine's `apply` and prelude.
const NON_STYLE_METHODS: &[&str] = &[
    "map",
    "child",
    "children",
    "content",
    "trigger",
    "input",
    "decrement_button",
    "increment_button",
    "controls_right",
    "when",
    "on_click",
    "token",
    "on_token_click",
    "on_token_hover",
    "on_mouse_move",
    "on_window_mouse_move",
    "on_hover",
    "on_key_down",
    "on_key_up",
    "on_modifiers_changed",
    "on_mouse_down",
    "on_mouse_up",
    "on_window_mouse_up",
    "on_mouse_down_out",
    "on_drop",
    "on_size_change",
    "drag_paths",
    "on_scroll_wheel",
    "on_pinch",
    "on_action",
    "key_context",
    "image",
    "fallback",
    "header",
    "footer",
    "panel",
    "aria_level",
    "keep_mounted",
    "on_item_click",
    "on_item_secondary_click",
    "on_change",
    "on_step",
    "on_open_change",
    "on_confirm",
    "on_dismiss",
    "disabled",
    "selected",
    "checked",
    "accessibility_label",
    "tooltip",
    "role",
    "aria_selected",
    "aria_active_descendant",
    "track_focus",
    "track_scroll",
    "with_item_to_measure_index",
    "content_focus_handle",
    "tab_index",
    "tab_stop",
    "href",
    "id",
    "overflow_scroll",
    "overflow_x_scroll",
    "overflow_y_scroll",
    "overflow_scrollbar",
    "overflow_x_scrollbar",
    "overflow_y_scrollbar",
    "mode",
    "scroll_size",
    "viewport_from_layout",
    "size_range",
    "on_resize",
    "set_position",
    "pressed",
    "start",
    "range_style",
    "cell_style",
    "cell_active_style",
    "caret_style",
    // The dock commands. Not behaviours in the reflected sense either: no
    // handler crosses, only the container an element names and what it asks
    // of it. See `crate::view::dock::DockCommand`.
    "select_tab",
    "close_panel",
    "toggle_zoom",
    "drag_tab",
    "drop_tab",
    "toggle_dock",
    "resize_dock",
    "value",
    "indeterminate",
    "axis",
    "row_count",
    "column_count",
    "open",
    "default_open",
    "overlay_closable",
    "anchor",
    "frame_budget",
    "mouse_button",
    "open_delay",
    "close_delay",
    "transition",
    "spring",
    "frames",
    "loop",
    "spin",
    "hover",
    "active",
    "focus",
];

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
fn every_parametric_style_is_classified() {
    let (_, parametric) = style_methods();
    assert!(!parametric.is_empty());
    for name in parametric {
        assert_ne!(
            argument_of(name),
            Argument::Unrecognized,
            "`{name}` takes an argument the probe does not recognize; give it a \
             literal in `argument_of` before the declarations claim it accepts nothing"
        );
    }
}

#[test]
fn colors_require_concrete_values_from_the_theme_api() {
    let declarations = base_declarations();
    for name in color_token_names() {
        assert!(
            declarations.contains(&format!("    | \"{name}\"\n")),
            "`{name}` is missing from ColorToken"
        );
    }
    assert!(declarations.contains("export type Color = `#${string}`;"));
    assert!(!declarations.contains("ColorToken | `#${string}`"));
}

#[test]
fn every_element_method_is_accounted_for() {
    let declared = element_methods(&base_declarations());
    let styles: Vec<&String> = declared
        .iter()
        .filter(|name| !NON_STYLE_METHODS.contains(&name.as_str()))
        .collect();

    assert_eq!(
        styles.len(),
        style::known_names().len(),
        "the declared style methods and the runtime's style table have diverged"
    );
    assert_eq!(
        declared.len(),
        styles.len() + NON_STYLE_METHODS.len(),
        "an element method is declared that this test does not know about"
    );

    let mut sorted = styles.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(
        sorted.len(),
        styles.len(),
        "a style method is declared twice"
    );
}

#[test]
fn no_style_method_collides_with_an_element_method() {
    // A collision would emit the same member twice and make the whole file
    // invalid TypeScript, so it has to fail here rather than in an editor.
    for name in style::known_names() {
        assert!(
            !NON_STYLE_METHODS.contains(&name),
            "`{name}` is both a style method and an element method"
        );
    }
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
