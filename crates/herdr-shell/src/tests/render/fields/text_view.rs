use crate::ScriptView;
use crate::host::policy::Policy;
use crate::tests::render::{RootedScriptView, render_spec};
use crate::tests::window::isolated_runtime;
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};
use std::ops::Deref;
use std::rc::Rc;

#[gpui::test]
fn text_view_records_format_content_and_behavior(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View } from "gpui-kit";
import { TextView } from "gpui-base";
export default class RichText extends View {
  render() {
    return TextView.html("message", "<p>Hello <strong>world</strong></p>")
      .selectable(true)
      .scrollable(false)
      .on_link_click((_url, _cx) => {});
  }
}
"#;
    let view_type = runtime.load_source("rich-text.js", source).expect("load");
    let tree = render_spec(cx, &runtime, &view_type).expect("render");
    assert!(tree.contains("TextView html \"message\""), "{tree}");
    assert!(tree.contains("<strong>world</strong>"), "{tree}");
    assert!(tree.contains(":selectable"), "{tree}");
    assert!(tree.contains(":on_link_click(fn)"), "{tree}");
}

fn mount_text_view_link(
    cx: &mut TestAppContext,
    source: &str,
) -> (gpui::Entity<ScriptView>, VisualTestContext) {
    let runtime = isolated_runtime(cx);
    let view_type = runtime
        .load_source("text-view-link.js", source)
        .expect("load");
    let window = cx.add_window(move |window, cx| {
        let view = runtime
            .instantiate_view_with_policy(&view_type, Rc::new(Policy::new()), window, cx)
            .expect("instantiate");
        RootedScriptView(view)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));
    let view = window
        .root(&mut context)
        .expect("root")
        .read_with(&context, |root, _| root.0.clone());
    (view, context)
}

#[gpui::test]
fn text_view_opens_allowed_links_unless_a_callback_handles_them(cx: &mut TestAppContext) {
    use gpui::MouseButton;
    enum Action {
        Block,
        Open,
        Callback,
    }
    for format in ["markdown", "html"] {
        for (url, action) in [
            ("file:///tmp/text-view-link", Action::Block),
            ("test:example", Action::Block),
            ("/docs", Action::Block),
            ("https://", Action::Block),
            ("http://example.com/docs", Action::Open),
            ("https://example.com/docs", Action::Open),
            ("file:///tmp/text-view-link", Action::Callback),
            ("https://example.com/docs", Action::Callback),
        ] {
            let text = match format {
                "html" => format!(r#"<a href="{url}">example</a>"#),
                _ => format!("[example]({url})"),
            };
            let text = serde_json::to_string(&text).expect("text");
            let handler = match action {
                Action::Callback => {
                    ".on_link_click((url, cx) => { this.clicked = url; cx.notify(); })"
                }
                _ => "",
            };
            let source = format!(
                r#"
import {{ View }} from "gpui-kit";
import {{ TextView }} from "gpui-base";
export default class RichText extends View {{
  render() {{
    if (this.clicked) return "callback:" + this.clicked;
    return TextView.{format}("link", {text}){handler};
  }}
}}
"#
            );
            // The last opened URL belongs to the app and persists across clicks.
            for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
                let mut app = cx.new_app();
                let (view, mut context) = mount_text_view_link(&mut app, &source);
                let position = point(px(10.), px(10.));
                context.simulate_mouse_down(position, button, Modifiers::default());
                context.simulate_mouse_up(position, button, Modifiers::default());
                if matches!(action, Action::Callback) {
                    context.run_until_parked();
                    context.update(|window, cx| window.draw(cx).clear(cx));
                    let tree = context
                        .update(|_, cx| view.read(cx).snapshot().expect("snapshot").debug_tree());
                    assert!(
                        tree.contains(&format!("callback:{url}")),
                        "{format}: {url}, {button:?}: {tree}"
                    );
                }
                let opens = matches!(action, Action::Open) && button != MouseButton::Right;
                assert_eq!(
                    context.opened_url().as_deref(),
                    opens.then_some(url),
                    "{format}: {url}, {button:?}"
                );
                app.quit();
            }
        }
    }
}
