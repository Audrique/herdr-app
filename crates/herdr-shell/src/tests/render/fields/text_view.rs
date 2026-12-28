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
    policy: Policy,
) -> (gpui::Entity<ScriptView>, VisualTestContext) {
    let runtime = isolated_runtime(cx);
    let view_type = runtime
        .load_source("text-view-link.js", source)
        .expect("load");
    let window = cx.add_window(move |window, cx| {
        let view = runtime
            .instantiate_view_with_policy(&view_type, Rc::new(policy), window, cx)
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
                let (view, mut context) = mount_text_view_link(&mut app, &source, Policy::new());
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

#[gpui::test]
fn web_links_use_the_app_opener_with_platform_fallback(cx: &mut TestAppContext) {
    use gpui::MouseButton;
    use std::cell::RefCell;
    for element in [
        r#"TextView.markdown("url", "[example](https://example.com/)")"#,
        r#"Link.new("url").href("https://example.com/").child("example")"#,
        r#"div().id("url").child("example").on_click((_, cx) => cx.open_url("https://example.com/"))"#,
    ] {
        for handled in [true, false] {
            let mut app = cx.new_app();
            let source = format!(
                r#"
                import {{ div, View }} from "gpui-kit";
                import {{ TextView, Link }} from "gpui-base";
                export default class LinkTest extends View {{
                    render() {{ return {element}; }}
                }}"#
            );
            let calls = Rc::new(RefCell::new(Vec::new()));
            let urls = calls.clone();
            let policy = Policy::new().with_url_opener(move |url| {
                urls.borrow_mut().push(url.to_owned());
                handled
            });
            let (_view, mut context) = mount_text_view_link(&mut app, &source, policy);
            let point = point(px(10.), px(10.));
            context.simulate_mouse_down(point, MouseButton::Left, Modifiers::default());
            context.simulate_mouse_up(point, MouseButton::Left, Modifiers::default());
            assert_eq!(*calls.borrow(), ["https://example.com/"], "{element}");
            assert_eq!(
                context.opened_url(),
                (!handled).then(|| "https://example.com/".into())
            );
            app.quit();
        }
    }
}
