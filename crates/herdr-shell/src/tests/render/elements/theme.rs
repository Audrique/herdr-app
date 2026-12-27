use crate::tests::render::{draw_once, render_spec, script_object};
use crate::tests::window::isolated_runtime;
use gpui::TestAppContext;
use gpui_base::{Theme, ThemeAppearance, TypographyTokens};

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
    let tree = render_spec(cx, &runtime, &view_type).expect("render with cx.theme()");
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
    let (object, mut context) = script_object(cx, &runtime, &view_type);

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
        || !Object.isFrozen(theme.radius)
        || !Object.isFrozen(theme.typography)
        || !Object.values(theme.typography).every(Object.isFrozen)) {
      throw new Error("theme snapshot must be deeply frozen");
    }
    return "semantic";
  }
}
"#;
    let view_type = runtime
        .load_source("read-only-context-theme.js", source)
        .expect("load");
    let (object, mut context) = script_object(cx, &runtime, &view_type);

    context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("all nested theme token groups must be read-only");
}

#[gpui::test]
fn theme_family_names_survive_the_script_snapshot(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View } from "gpui-kit";
export default class TypeScale extends View {
  render(cx) {
    const { sans, mono } = cx.theme().typography;
    return sans === 'a"\t\\b\nc' && mono === "d\re" ? "round trip" : "corrupted";
  }
}
"#;
    let view_type = runtime.load_source("family-name.js", source).unwrap();
    let (object, mut context) = script_object(cx, &runtime, &view_type);
    let tree = context
        .update(|window, cx| {
            let fonts = &mut gpui_base::Theme::global_mut(cx).tokens.typography;
            fonts.sans = "a\"\t\\b\nc".into();
            fonts.mono = "d\re".into();
            runtime.render_to_spec(&object, None, window, cx)
        })
        .expect("read the active theme");
    assert!(tree.contains("round trip"), "{tree}");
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
    let (object, mut context) = script_object(cx, &runtime, &view_type);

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
        crate::runtime::theme_tokens::sync(cx);
    });

    assert!(
        crate::runtime::theme_tokens::token_color("background").is_some(),
        "semantic tokens must resolve without an open call scope"
    );
    assert!(crate::runtime::theme_tokens::token_color("primary").is_some());
    assert!(crate::runtime::theme_tokens::token_color("not_a_token").is_none());
}

fn draw_theme_change(cx: &mut TestAppContext, change: &str) -> (String, Theme) {
    let runtime = isolated_runtime(cx);
    let source = r##"
import { View } from "gpui-kit";
import { set_theme } from "gpui-base";
const color = "#111111";
const tokens = {
  colors: {
    background: color, foreground: color, surface: color, surface_foreground: color,
    primary: color, primary_foreground: color, secondary: color, secondary_foreground: color,
    muted: color, muted_foreground: color, accent: color, accent_foreground: color,
    destructive: color, destructive_foreground: color, border: color, input: color,
    ring: color, selection: color,
  },
  spacing: { xxs: 2, xs: 4, sm: 8, md: 12, lg: 16, xl: 24, xxl: 32 },
  radius: { none: 0, sm: 3, md: 6, lg: 8, xl: 12, full: 9999 },
};
export default class ThemeSwitch extends View {
  init() {
    CHANGE
    try { set_theme({ appearance: "dark", tokens }); }
    catch (error) { this.error = String(error); }
  }
  render(cx) {
    const t = cx.theme();
    return this.error || [t.appearance, t.is_dark, t.surface, t.colors.surface,
      t.typography.md.size, t.spacing.sm, t.radius.md].join("|");
  }
}
"##
    .replace("CHANGE", change);
    let view_type = runtime.load_source("theme-switch", &source).expect("load");
    let (view, mut context) = draw_once(cx, &runtime, &view_type);
    context.update(|_, cx| {
        let snapshot = view.read(cx).snapshot().expect("theme view");
        (snapshot.debug_tree(), Theme::global(cx))
    })
}

#[gpui::test]
fn javascript_replaces_the_palette_and_can_override_one_text_size(cx: &mut TestAppContext) {
    let (read, theme) = draw_theme_change(cx, "");
    assert!(read.contains("dark|true|#111111|#111111|16|8|6"), "{read}");
    assert_eq!(theme.appearance, ThemeAppearance::Dark);
    let mut expected = TypographyTokens::default();
    assert_eq!(theme.tokens.typography, expected);

    let (read, theme) = draw_theme_change(cx, "tokens.typography = { md: { size: 12 } };");
    assert!(read.contains("dark|true|#111111|#111111|12|8|6"), "{read}");
    expected.md.size = gpui::px(12.);
    assert_eq!(theme.tokens.typography, expected);
}

#[gpui::test]
fn invalid_scales_leave_the_active_theme_untouched(cx: &mut TestAppContext) {
    for (change, why) in [
        ("tokens.typography = { md: { size: 0 } };", "above zero"),
        ("tokens.radius.lg = -2;", "non-negative"),
        ("delete tokens.spacing.md;", "missing field"),
        ("delete tokens.colors.ring;", "missing field"),
    ] {
        let (read, theme) = draw_theme_change(cx, change);
        assert!(read.contains(why), "{change}: {read}");
        assert_eq!(theme.appearance, ThemeAppearance::Light);
        assert_eq!(theme.tokens, gpui_base::SemanticThemeTokens::default());
    }
}
