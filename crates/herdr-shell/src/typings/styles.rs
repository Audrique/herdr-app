//! Probe the runtime style table for accepted values. This keeps reflected and
//! handwritten methods on the same path as script calls.

use crate::{
    components::{a11y, style},
    runtime::theme_tokens::COLOR_TOKEN_NAMES,
    runtime::value::Bridged,
};
use gpui::StyleRefinement;
use std::fmt::Write as _;

pub(super) fn style_methods() -> (Vec<&'static str>, Vec<&'static str>) {
    style::known_names()
        .into_iter()
        .partition(|name| style::param_style_name(name).is_none())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Argument {
    String,
    Length,
    DefiniteLength,
    AbsoluteLength,
    Color,
    Number,
    /// Nothing the probe recognizes. Emitted as `never` rather than `any` so a
    /// style method added to the runtime without a matching literal here fails
    /// loudly at the first call site instead of silently accepting anything.
    Unrecognized,
}

impl Argument {
    fn ts_type(self) -> &'static str {
        match self {
            Argument::String => "string",
            Argument::Length => "Length",
            Argument::DefiniteLength => "DefiniteLength",
            Argument::AbsoluteLength => "AbsoluteLength",
            Argument::Color => "Color",
            Argument::Number => "number",
            Argument::Unrecognized => "never",
        }
    }
}

pub(super) fn argument_of(name: &str) -> Argument {
    if name == "font_family" {
        return Argument::String;
    }
    if name == "font_weight" {
        return Argument::Number;
    }
    let accepts = |value: Bridged| style::apply_param(name, &[value], StyleRefinement::default());

    if accepts(Bridged::Str("#ff0000".into())).is_ok() {
        Argument::Color
    } else if accepts(Bridged::Str("auto".into())).is_ok() {
        Argument::Length
    } else if accepts(Bridged::Str("50%".into())).is_ok() {
        Argument::DefiniteLength
    } else if accepts(Bridged::Str("12px".into())).is_ok() {
        Argument::AbsoluteLength
    } else if accepts(Bridged::Number(1.)).is_ok() {
        Argument::Number
    } else {
        Argument::Unrecognized
    }
}

pub(super) fn base_color_token_type() -> String {
    let mut out = String::new();
    out.push_str("  /** Every semantic color token the installed Base palette defines. */\n");
    out.push_str("  export type ColorToken =\n");
    for name in COLOR_TOKEN_NAMES {
        let _ = writeln!(out, "    | \"{name}\"");
    }
    out.push_str("    ;\n\n");
    out
}

pub(super) fn color_types() -> String {
    let mut out = String::new();
    out.push_str("  /**\n");
    out.push_str("   * A concrete `#rgb`, `#rrggbb`, or `#rrggbbaa` color value.\n");
    out.push_str("   * Read semantic colors from `cx.theme().colors`; bare token names are\n");
    out.push_str("   * intentionally not accepted.\n");
    out.push_str("   */\n");
    out.push_str("  export type Color = `#${string}`;\n\n");
    out
}

pub(super) fn role_type() -> String {
    let mut out = String::new();
    out.push_str("  /**\n");
    out.push_str("   * An accessibility role, mirroring `gpui::Role` in snake_case.\n");
    out.push_str("   *\n");
    out.push_str("   * `generic_container` is deliberately absent: GPUI filters that role\n");
    out.push_str("   * out of the accessibility tree, so an element carrying it announces\n");
    out.push_str("   * nothing while looking as though it announced something.\n");
    out.push_str("   */\n");
    out.push_str("  export type Role =\n");
    for name in a11y::role_names() {
        let _ = writeln!(out, "    | \"{name}\"");
    }
    out.push_str("    ;\n\n");
    out
}

pub(super) fn anchor_type() -> String {
    let mut out = String::new();
    out.push_str("  /**\n");
    out.push_str("   * Which corner of an anchored surface is pinned to its trigger,\n");
    out.push_str("   * mirroring `gpui::Anchor` in snake_case.\n");
    out.push_str("   */\n");
    out.push_str("  export type Anchor =\n");
    for name in crate::runtime::placement::ANCHOR_NAMES {
        let _ = writeln!(out, "    | \"{name}\"");
    }
    out.push_str("    ;\n\n");
    out.push_str("  /**\n");
    out.push_str("   * A pointer button, for `on_mouse_down`, `on_mouse_up` and which one opens\n");
    out.push_str("   * a `Popover`. HERDR: `back` and `forward` are the mouse's side buttons.\n");
    out.push_str("   */\n");
    let buttons = crate::components::mouse::names().join("\" | \"");
    let _ = writeln!(out, "  export type MouseButton = \"{buttons}\";\n");
    out
}

pub(super) fn parametric_styles(names: &[&'static str]) -> String {
    let mut out = String::new();
    out.push_str("\n    // Style methods that take an argument. Which length type a method\n");
    out.push_str("    // accepts follows its Rust signature, so `.p(\"auto\")` and\n");
    out.push_str("    // `.rounded(\"50%\")` are type errors here for the same reason they\n");
    out.push_str("    // throw at run time.\n");
    for name in names {
        out.push_str(&doc_comment(style::documentation(name), 4));
        let _ = writeln!(
            out,
            "    {name}<Self extends Element>(this: Self, value: {}): Self;",
            argument_of(name).ts_type()
        );
    }
    out
}

pub(super) fn nullary_styles(names: &[&'static str]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "\n    // The {} no-argument style methods, generated from GPUI's reflection\n    \
         // table. A name here is a name the runtime dispatches, and the\n    \
         // documentation is GPUI's own.",
        names.len()
    );
    for name in names {
        out.push_str(&doc_comment(style::documentation(name), 4));
        let _ = writeln!(out, "    {name}<Self extends Element>(this: Self): Self;");
    }
    out
}

fn doc_comment(documentation: Option<&str>, indent: usize) -> String {
    let Some(text) = documentation else {
        return String::new();
    };

    let pad = " ".repeat(indent);
    // A doc that closed the comment early would take the rest of the file with
    // it. Upstream has none today; this costs one scan to keep it that way.
    let text = text.replace("*/", "*\u{200b}/");
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());

    let Some(first) = lines.next() else {
        return String::new();
    };
    let rest: Vec<&str> = lines.collect();

    if rest.is_empty() {
        return format!("{pad}/** {} */\n", first.trim());
    }

    let mut out = format!("{pad}/**\n{pad} * {}\n", first.trim());
    for line in rest {
        let _ = writeln!(out, "{pad} *\n{pad} * {}", line.trim());
    }
    let _ = writeln!(out, "{pad} */");
    out
}
