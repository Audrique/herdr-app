//! End-to-end QuickJS render tests, including native layout and events.

mod components;
mod controls;
mod elements;
mod fields;
mod input;
mod lists;
mod loading;
mod nested;
mod overlays;

use crate::ScriptView;
use crate::tests::window::{blank_window, isolated_runtime};
use gpui::TestAppContext;

const COUNTER: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex, Button } from "gpui-base";

export default class Counter extends View {
  init() {
    this.count = 0;
  }

  render(cx) {
    return v_flex()
      .size_full()
      .items_center()
      .gap_2()
      .p(16)
      .bg(`#ffffff`)
      .child(div().text_color(`#111111`).child(`Count: ${this.count}`))
      .child(
        Button.new("increment")
          .px(12)
          .py(6)
          .rounded(6)
          .bg(`#2563eb`)
          .on_click((event, cx) => {
            this.count += 1;
            cx.notify();
          })
          .child(div().text_color(`#ffffff`).child("Increment")),
      );
  }
}
"#;

/// The entry name only affects diagnostics, but each engine has its own
/// convention and the tests should read the way real code does.
const ENTRY: &str = "counter.js";

struct RootedScriptView(gpui::Entity<ScriptView>);

impl gpui::Render for RootedScriptView {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        self.0.clone()
    }
}

/// Renders `source` once and returns the message it failed with.
fn render_error(cx: &mut TestAppContext, name: &str, source: &str) -> String {
    let runtime = isolated_runtime(cx);
    let view_type = runtime.load_source(name, source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect_err("the script must fail where the call was written")
        .to_string()
}
