use crate::ScriptView;
use crate::tests::window::{blank_window, isolated_runtime};
use gpui::{TestAppContext, VisualTestContext};
use std::ops::Deref;

#[gpui::test]
fn render_context_exposes_base_aligned_theme_tokens(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
export default class Themed extends View {
  render(cx) {
    return div()
      .text_color(cx.theme().foreground)
      .bg(cx.theme().surface)
      .p(cx.theme().spacing.md)
      .rounded(cx.theme().radius.md).child("semantic");
  }
}

"#;
    let view_type = runtime
        .load_source("context-theme.js", source)
        .expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");
    let tree = context.update(|window, cx| {
        runtime
            .render_to_spec(&object, None, window, cx)
            .expect("render with cx.theme()")
    });
    assert!(
        tree.contains("text_color[Str(\"#"),
        "theme color was not resolved: {tree}"
    );
    assert!(
        tree.contains("p[Number("),
        "theme spacing was not resolved: {tree}"
    );
}

#[gpui::test]
fn repeated_theme_reads_cross_the_snapshot_boundary_once(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View } from "gpui-kit";

let snapshotReads = 0;
const readSnapshot = globalThis.__theme_snapshot;
globalThis.__theme_snapshot = () => {
  snapshotReads += 1;
  return readSnapshot();
};

export default class Themed extends View {
  render(cx) {
    cx.theme();
    cx.theme();
    cx.theme();
    return `${snapshotReads}:${cx.theme().appearance}`;
  }
}
"#;
    let view_type = runtime
        .load_source("cached-context-theme.js", source)
        .expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let first = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("one render must transfer one theme snapshot");
    assert!(
        first.contains("text \"1:light\""),
        "unexpected theme: {first}"
    );
    let unchanged = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("an unchanged later render must reuse the transferred theme snapshot");
    assert!(
        unchanged.contains("text \"1:light\""),
        "unchanged theme crossed the snapshot boundary again: {unchanged}"
    );

    context.update(|_, cx| {
        gpui_base::Theme::global_mut(cx).appearance = gpui_base::ThemeAppearance::Dark;
    });
    let changed = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("a changed appearance must refresh the transferred theme snapshot");
    assert!(
        changed.contains("text \"2:dark\""),
        "changed theme did not cross the snapshot boundary exactly once: {changed}"
    );
}

#[gpui::test]
fn render_context_theme_snapshot_is_deeply_readonly(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
export default class Themed extends View {
  render(cx) {
    const theme = cx.theme();
    if (!Object.isFrozen(theme)
        || !Object.isFrozen(theme.colors)
        || !Object.isFrozen(theme.spacing)
        || !Object.isFrozen(theme.radius)) {
      throw new Error("theme snapshot must be deeply frozen");
    }
    return "semantic";
  }
}
"#;
    let view_type = runtime
        .load_source("read-only-context-theme.js", source)
        .expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("all nested theme token groups must be read-only");
}

#[gpui::test]
fn render_context_theme_rejects_a_stale_context(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
export default class Themed extends View {
  render(cx) {
    if (this.savedTheme) this.savedTheme();
    else this.savedTheme = cx.theme;
    return "semantic";
  }
}
"#;
    let view_type = runtime
        .load_source("stale-context-theme.js", source)
        .expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("first render captures cx.theme");
    let error = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect_err("a theme reader from an earlier render must be stale");
    assert!(
        error.to_string().contains("cx is no longer valid"),
        "{error}"
    );
}

#[gpui::test]
fn theme_tokens_resolve_outside_a_call_scope(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        gpui_base::Theme::global_mut(cx).tokens.colors.background = gpui::white();
        gpui_base::Theme::global_mut(cx).tokens.colors.primary = gpui::white();
        crate::materialize::theme_tokens::sync(cx);
    });

    // Materialization happens after the call scope closes, so a palette that
    // could only be read through the scope resolved every color to `None` and
    // painted an unstyled black window. This is that regression.
    assert!(
        crate::materialize::theme_tokens::token_color("background").is_some(),
        "semantic tokens must resolve without an open call scope"
    );
    assert!(crate::materialize::theme_tokens::token_color("primary").is_some());
    assert!(crate::materialize::theme_tokens::token_color("not_a_token").is_none());
}

#[gpui::test]
fn javascript_can_replace_the_active_gpui_base_theme(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r##"
import { View, div } from "gpui-kit";
import { set_theme } from "gpui-base";
export default class ThemeSwitch extends View {
  init() {
    const color = "#111111";
    set_theme({ appearance: "dark", tokens: {
      colors: {
        background: color, foreground: color, surface: color, surface_foreground: color,
        primary: color, primary_foreground: color, secondary: color, secondary_foreground: color,
        muted: color, muted_foreground: color, accent: color, accent_foreground: color,
        destructive: color, destructive_foreground: color, border: color, input: color, ring: color,
        selection: color,
      },
      spacing: { xxs: 2, xs: 4, sm: 8, md: 12, lg: 16, xl: 24, xxl: 32 },
      radius: { none: 0, sm: 3, md: 6, lg: 8, xl: 12, full: 9999 },
    }});
  }
  render(cx) { return div(); }
}
"##;
    let view_type = runtime.load_source("theme-switch", source).expect("load");
    let loaded = runtime.clone();
    let window = cx.add_window(move |window, cx| {
        let object = loaded.instantiate(&view_type, window, cx).unwrap();
        ScriptView::new(loaded, object)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));

    context.update(|_, cx| {
        assert_eq!(
            gpui_base::Theme::global(cx).appearance,
            gpui_base::ThemeAppearance::Dark
        );
    });
}

/// A script states its type scale, and the chrome the shell draws follows it.
///
/// The regression this guards is a dense application with oversized
/// notifications: everything `ShellRoot` draws for itself states no text size
/// and inherited GPUI's 16px default, while the components an application
/// builds set their own — so a window drawn at 12px got 16px toasts over it.
/// `md` is the base, and it is an override: a theme that says nothing about
/// type keeps the scale it was given.
#[gpui::test]
fn javascript_can_state_the_type_scale(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r##"
import { View, div } from "gpui-kit";
import { set_theme } from "gpui-base";
const color = "#111111";
const base = {
  colors: {
    background: color, foreground: color, surface: color, surface_foreground: color,
    primary: color, primary_foreground: color, secondary: color, secondary_foreground: color,
    muted: color, muted_foreground: color, accent: color, accent_foreground: color,
    destructive: color, destructive_foreground: color, border: color, input: color, ring: color,
    selection: color,
  },
  spacing: { xxs: 2, xs: 4, sm: 8, md: 12, lg: 16, xl: 24, xxl: 32 },
  radius: { none: 0, sm: 3, md: 6, lg: 8, xl: 12, full: 9999 },
};
export default class TypeScale extends View {
  init() {
    // Only what this application has an opinion about. The line height, the
    // weight and both font families are left as they are.
    set_theme({ appearance: "light", tokens: { ...base, typography: { md: { size: 12 } } } });
  }
  render(cx) { return div(); }
}
"##;
    let view_type = runtime.load_source("type-scale", source).expect("load");
    let loaded = runtime.clone();
    let window = cx.add_window(move |window, cx| {
        let object = loaded.instantiate(&view_type, window, cx).unwrap();
        ScriptView::new(loaded, object)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));

    context.update(|_, cx| {
        let typography = gpui_base::Theme::global(cx).tokens.typography.clone();
        assert_eq!(
            typography.md.size,
            gpui::px(12.),
            "the size the script stated is the one the theme carries"
        );
        assert_eq!(
            typography.md.line_height,
            gpui_base::TypographyTokens::default().md.line_height,
            "and an entry it left out keeps the value it had"
        );
        assert_eq!(
            typography.sans,
            gpui_base::TypographyTokens::default().sans,
            "including the font families, which it never mentioned"
        );
        assert_eq!(
            typography.sm.size,
            gpui_base::TypographyTokens::default().sm.size,
            "and the steps beside the one it named"
        );
    });
}

/// A size that cannot be drawn is refused rather than applied.
#[gpui::test]
fn a_type_scale_of_zero_is_refused(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r##"
import { View, div } from "gpui-kit";
import { set_theme } from "gpui-base";
const color = "#111111";
export default class ZeroScale extends View {
  init() {
    this.refused = "";
    try {
      set_theme({ appearance: "light", tokens: {
        colors: {
          background: color, foreground: color, surface: color, surface_foreground: color,
          primary: color, primary_foreground: color, secondary: color, secondary_foreground: color,
          muted: color, muted_foreground: color, accent: color, accent_foreground: color,
          destructive: color, destructive_foreground: color, border: color, input: color,
          ring: color, selection: color,
        },
        spacing: { xxs: 2, xs: 4, sm: 8, md: 12, lg: 16, xl: 24, xxl: 32 },
        radius: { none: 0, sm: 3, md: 6, lg: 8, xl: 12, full: 9999 },
        typography: { md: { size: 0 } },
      }});
    } catch (error) {
      this.refused = String(error && error.message ? error.message : error);
    }
  }
  render(cx) { return div().child(this.refused || "applied"); }
}
"##;
    let view_type = runtime.load_source("zero-scale", source).expect("load");
    let loaded = runtime.clone();
    let window = cx.add_window(move |window, cx| {
        let object = loaded.instantiate(&view_type, window, cx).unwrap();
        ScriptView::new(loaded, object)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));

    context.update(|_, cx| {
        assert_eq!(
            gpui_base::Theme::global(cx).tokens.typography.md.size,
            gpui_base::TypographyTokens::default().md.size,
            "a refused scale leaves the one that was working alone"
        );
    });
}
