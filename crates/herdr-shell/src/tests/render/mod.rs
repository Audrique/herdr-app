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

use crate::quickjs::{ViewObject, ViewType};
use crate::tests::window::{blank_window, draw_view, isolated_runtime};
use crate::view::root::ShellRoot;
use crate::{ScriptView, ShellRuntime};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use std::ops::Deref;
use std::rc::Rc;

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

// A spec needs a window for host calls but never participates in layout.
fn script_object(
    cx: &mut TestAppContext,
    runtime: &Rc<ShellRuntime>,
    view_type: &ViewType,
) -> (ViewObject, VisualTestContext) {
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(view_type, window, cx))
        .expect("instantiate");
    (object, context)
}

fn render_spec(
    cx: &mut TestAppContext,
    runtime: &Rc<ShellRuntime>,
    view_type: &ViewType,
) -> anyhow::Result<String> {
    let (object, mut context) = script_object(cx, runtime, view_type);
    context.update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
}

fn render_error(cx: &mut TestAppContext, name: &str, source: &str) -> String {
    let runtime = isolated_runtime(cx);
    let view_type = runtime.load_source(name, source).expect("load");
    render_spec(cx, &runtime, &view_type)
        .expect_err("the script must fail where the call was written")
        .to_string()
}

fn draw_once(
    cx: &mut TestAppContext,
    runtime: &Rc<ShellRuntime>,
    view_type: &ViewType,
) -> (Entity<ScriptView>, VisualTestContext) {
    let mut context = blank_window(cx);
    let view = context
        .update(|window, cx| runtime.instantiate_view(view_type, window, cx))
        .expect("instantiate");
    draw_view(&mut context, &view);
    (view, context)
}

// The script itself is the window root.
fn script_window(
    cx: &mut TestAppContext,
    runtime: &Rc<ShellRuntime>,
    view_type: &ViewType,
) -> (Entity<ScriptView>, VisualTestContext) {
    let window = cx.add_window(|window, cx| {
        let object = runtime
            .instantiate(view_type, window, cx)
            .expect("instantiate");
        ScriptView::new(Rc::clone(runtime), object)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let view = window.root(&mut context).expect("view");
    (view, context)
}

// Keep the script mounted as a child across frames so focus, input and
// lazy lists follow the same entity after a redraw.
fn child_window(
    cx: &mut TestAppContext,
    runtime: &Rc<ShellRuntime>,
    view_type: &ViewType,
) -> (Entity<ScriptView>, VisualTestContext) {
    let window = cx.add_window(|window, cx| {
        RootedScriptView(
            runtime
                .instantiate_view(view_type, window, cx)
                .expect("instantiate"),
        )
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let view = window
        .root(&mut context)
        .expect("root view")
        .read_with(&context, |root, _| root.0.clone());
    (view, context)
}

// Native controls that rely on shell services need the full ShellRoot.
fn shell_window<'a>(
    cx: &'a mut TestAppContext,
    runtime: &Rc<ShellRuntime>,
    view_type: &ViewType,
) -> (Entity<ShellRoot>, &'a mut VisualTestContext) {
    cx.add_window_view(|window, cx| {
        let object = runtime
            .instantiate(view_type, window, cx)
            .expect("instantiate");
        let view = cx.new(|_| ScriptView::new(Rc::clone(runtime), object));
        ShellRoot::new(view.into(), window, cx)
    })
}
