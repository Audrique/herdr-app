//! The application catalog, native style probes and host registry supply the
//! dynamic parts. Templates are partial declarations in emission order.

mod components;
mod editor;
mod host;
mod styles;
#[cfg(test)]
mod tests;

use crate::{FrozenComponentRegistry, runtime::scope::ScopePhase};
pub use editor::write_type_declarations;
use std::fmt::Write as _;

/// Emit deterministic declarations for the application’s frozen component catalog.
pub fn type_declarations(components: &FrozenComponentRegistry) -> String {
    let (nullary, parametric) = styles::style_methods();

    let mut out = String::with_capacity(160 * 1024);
    out.push_str(
        &concat!(include_str!("templates/header.d.ts.in"), "\n")
            .replace("{version}", crate::application::manifest::SHELL_VERSION),
    );
    out.push_str("declare module \"gpui-kit\" {\n");
    out.push_str(concat!(include_str!("templates/kit/values.d.ts.in"), "\n"));
    out.push_str(&styles::color_types());
    out.push_str(&styles::role_type());
    out.push_str(&styles::anchor_type());
    out.push_str(include_str!("templates/kit/views.d.ts.in"));
    // The union permits registered children with their own signatures for native methods.
    out.push_str("  export type Element = NativeElement");
    for descriptor in components.descriptors() {
        let _ = write!(
            out,
            " | import(\"gpui-component\").{}Element",
            descriptor.name()
        );
    }
    out.push_str(";\n\n");
    out.push_str("  /** The fluent builder returned by native and Base element factories. */\n");
    out.push_str("  export interface NativeElement {\n");
    out.push_str(concat!(
        include_str!("templates/methods/children.d.ts.in"),
        "\n",
        include_str!("templates/methods/events.d.ts.in"),
        include_str!("templates/methods/behavior.d.ts.in"),
        include_str!("templates/methods/controls.d.ts.in"),
    ));
    out.push_str(&styles::parametric_styles(&parametric));
    out.push_str(&styles::nullary_styles(&nullary));
    out.push_str("  }\n");
    out.push_str(concat!(
        include_str!("templates/kit/elements.d.ts.in"),
        "\n"
    ));
    out.push_str(concat!(include_str!("templates/kit/window.d.ts.in"), "\n"));
    out.push_str(include_str!("templates/kit/capabilities.d.ts.in"));
    out.push_str(include_str!("templates/kit/scheduling.d.ts.in"));
    out.push_str("}\n\n");
    out.push_str("declare module \"gpui\" {\n  export * from \"gpui-kit\";\n}\n\n");
    out.push_str("declare module \"gpui-base\" {\n");
    out.push_str(concat!(
        include_str!("templates/base/imports.d.ts.in"),
        "\n"
    ));
    out.push_str(&styles::base_color_token_type());
    out.push_str(concat!(include_str!("templates/base/shared.d.ts.in"), "\n"));
    out.push_str(include_str!("templates/inline_tokens.d.ts.in"));
    out.push_str(concat!(
        include_str!("templates/base/controls.d.ts.in"),
        include_str!("templates/base/calendar_and_tables.d.ts.in"),
        "\n",
        include_str!("templates/base/panels_and_menus.d.ts.in"),
        "\n",
        include_str!("templates/base/scroll.d.ts.in"),
        "\n",
        include_str!("templates/base/input.d.ts.in"),
        "\n",
        include_str!("templates/base/slider_and_otp.d.ts.in"),
        "\n",
        include_str!("templates/base/dock.d.ts.in"),
        "\n",
    ));
    out.push_str("}\n\n");
    out.push_str("declare module \"gpui-component\" {\n");
    out.push_str("  import { ClickEvent, Context, Element, NativeElement } from \"gpui-kit\";\n");
    out.push_str(include_str!("templates/inline_tokens.d.ts.in"));
    components::append(&mut out, components);
    out.push_str("}\n\n");
    out.push_str("declare module \"gpui-shell\" {\n");
    out.push_str(&shell_types());
    out.push_str("}\n\n");
    out.push_str("declare module \"gpui-fps\" {\n");
    out.push_str(include_str!("templates/fps.d.ts.in"));
    out.push_str("}\n");
    out.push_str(include_str!("templates/standard.d.ts.in"));
    out.push_str(&host::declarations());
    out.push_str(include_str!("templates/globals.d.ts.in"));
    out
}

fn shell_types() -> String {
    let mut out = String::new();
    out.push_str("  /** The string forms accepted by gpui-shell's length bridge. */\n");
    out.push_str("  export type LengthString = `${number}px` | `${number}rem` | `${number}%`;\n\n");
    out.push_str("  /** The gpui-shell call scope reported by `cx.phase()`; unrelated to gpui::DispatchPhase. */\n");
    out.push_str("  export type ScopePhase =\n");
    for phase in [
        ScopePhase::Render,
        ScopePhase::Event,
        ScopePhase::Task,
        ScopePhase::Layout,
    ] {
        let _ = writeln!(out, "    | \"{}\"", phase.as_str());
    }
    out.push_str("    | \"none\"\n    ;\n\n");
    out.push_str(concat!(include_str!("templates/shell.d.ts.in"), "\n"));
    out
}
