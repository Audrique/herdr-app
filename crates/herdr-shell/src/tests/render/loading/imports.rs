use crate::host::capability::Capabilities;
use crate::tests::render::RootedScriptView;
use crate::tests::window::{blank_window, draw_view, isolated_runtime, snapshot_text};
use crate::{HostModule, HostValue, ShellRuntime};
use gpui::{TestAppContext, VisualTestContext};
use std::cell::Cell;
use std::ops::Deref;
use std::rc::Rc;

#[gpui::test]
fn reload_evaluates_modules_under_the_views_frozen_capabilities(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let observed = Rc::new(Cell::new(false));
    crate::export_module(HostModule::new("audit").function("observe", {
        let observed = observed.clone();
        move |_| {
            observed.set(
                crate::runtime::scope::policy()
                    .capabilities()
                    .has_read_access(),
            );
            Ok(HostValue::from(true))
        }
    }))
    .expect("`audit` is not a reserved name");

    let temp = crate::tests::TempTree::new("reload-policy");
    let directory = temp.path();
    let source = |caption: &str| {
        format!(
            "import {{ div, View }} from \"gpui-kit\";\n\
             import {{ observe }} from \"audit\";\n\
             observe();\n\
             export default class Panel extends View {{\n\
               render() {{ return \"{caption}\"; }}\n\
             }}"
        )
    };
    std::fs::write(directory.join("main.js"), source("first")).expect("initial source");

    crate::set_capabilities(Capabilities::new().read_roots([directory.to_owned()]));
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let mut context = blank_window(cx);
    let view = context.update(|window, cx| {
        let view_type = runtime.load_app(directory, "main.js").expect("load");
        runtime
            .instantiate_view(&view_type, window, cx)
            .expect("instantiate")
    });

    crate::set_capabilities(Capabilities::new());
    observed.set(false);
    std::fs::write(directory.join("main.js"), source("second")).expect("replacement source");
    context
        .update(|window, cx| {
            crate::application::watch::reload(&view, directory, "main.js", window, cx)
        })
        .expect("reload");
    assert!(
        observed.get(),
        "module evaluation must keep the view's frozen capability grant"
    );

    crate::clear_exported_modules();
}

#[gpui::test]
fn loading_a_second_application_keeps_the_first_dynamic_import_root(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let temp = crate::tests::TempTree::new("multi-root");
    let base = temp.path();
    let first = base.join("first");
    let second = base.join("second");
    std::fs::create_dir_all(&first).expect("first application");
    std::fs::create_dir_all(&second).expect("second application");
    std::fs::write(
        first.join("feature.js"),
        "export const label = 'first feature';",
    )
    .expect("first feature");
    std::fs::write(
        first.join("main.js"),
        "import { View } from \"gpui-kit\";\n\
         export default class First extends View {\n\
           init(_props, cx) {\n\
             this.label = 'waiting';\n\
             cx.spawn(async (cx) => {\n\
               await cx.sleep(1);\n\
               this.label = (await import('./feature.js')).label;\n\
               cx.notify();\n\
             });\n\
           }\n\
           render(cx) { return this.label; }\n\
         }",
    )
    .expect("first entry");
    std::fs::write(
        second.join("main.js"),
        "import { View } from \"gpui-kit\";\n\
         export default class Second extends View { render() { return 'second'; } }",
    )
    .expect("second entry");

    let mut context = blank_window(cx);
    let first_view = context.update(|window, cx| {
        let view_type = runtime.load_app(&first, "main.js").expect("load first");
        runtime
            .instantiate_view(&view_type, window, cx)
            .expect("instantiate first")
    });
    context.update(|window, cx| {
        let view_type = runtime.load_app(&second, "main.js").expect("load second");
        runtime
            .instantiate_view(&view_type, window, cx)
            .expect("instantiate second")
    });

    context
        .executor()
        .advance_clock(std::time::Duration::from_millis(2));
    context.run_until_parked();
    draw_view(&mut context, &first_view);
    let tree = snapshot_text(&mut context, &first_view);
    assert!(
        tree.contains("first feature"),
        "the first application's lazy import used the wrong root: {tree}"
    );
}

/// An unknown bare specifier says which built-ins this runtime has.
///
/// A script written against a different version of the runtime fails here, and
/// "cannot resolve module `gpui-base`" alone does not say whether the name is a
/// typo or the binary is older than the application it is loading.
#[gpui::test]
fn an_unknown_built_in_module_names_the_ones_that_exist(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);

    let temp = crate::tests::TempTree::new("unknown-module");
    let directory = temp.path();
    std::fs::write(
        directory.join("main.js"),
        "import { View } from \"gpui-kit\";\n\
         import { Button } from \"gpui-future\";\n\
         export default class Panel extends View { render() { return Button.new(\"x\"); } }\n",
    )
    .expect("main.js");

    let error = runtime
        .load_app(directory, "main.js")
        .expect_err("an unknown built-in must be refused");
    let message = error.to_string();
    for expected in [
        "`gpui-kit`",
        "`gpui-base`",
        "`gpui-fps`",
        "different versions",
    ] {
        assert!(
            message.contains(expected),
            "the refusal must name {expected}: {message}"
        );
    }
}

/// `.child()` names the mistake it was given.
///
/// Every retained handle in this API is a `{__handle}` wrapper, so a focus
/// handle reaching `.child()` used to arrive as an undefined element id and
/// fail as a numeric conversion error naming nothing.
#[gpui::test]
fn child_names_what_it_will_not_accept(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);

    let view_type = runtime
        .load_source(
            "wrong-child.js",
            r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Wrong extends View {
  init(_props, cx) {
    this.focus = cx.focus_handle();
  }
  render(cx) {
    return v_flex().child(this.focus);
  }
}
"#,
        )
        .expect("load");

    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");
    let error = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect_err("a focus handle is not a child");
    let message = error.to_string();
    assert!(
        message.contains("element, a string, or an entity"),
        "the refusal must say what it wanted: {message}"
    );
}

/// Every name this change adds is reachable from a script, under its documented
/// name and in its documented place.
///
/// A breadth test rather than a behavior one: each API's behavior is pinned by
/// its own test above, and what this catches is the other failure — a member
/// bound in the host but never reachable from the prelude, or reachable under
/// a name the documentation does not use. That mistake compiles, passes every
/// behavioral test, and is only found by someone reading the docs and typing
/// what they say.
///
/// The reads are called; the mutations are only checked to *be* functions,
/// because calling `toggle_fullscreen()` in a test window is not a breadth
/// check, it is a side effect.
#[gpui::test]
fn every_added_script_api_is_reachable_under_its_documented_name(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import {
  v_flex,
  Avatar,
  AvatarImage,
  AvatarFallback,
  Accordion,
  AccordionItem,
  AccordionHeader,
  AccordionPanel,
  AccordionTrigger,
  Pagination,
  pagination_items,
  CalendarState,
} from "gpui-base";

export default class Surface extends View {
  init(_props, cx) {
    this.missing = [];
    this.calendar = CalendarState.new();

    // `cx` members, and the one call that installs a keymap.
    for (const name of ["stop_propagation", "propagate", "bind_keys"]) {
      if (typeof cx[name] !== "function") this.missing.push(`cx.${name}`);
    }
    cx.bind_keys([{ keystroke: "ctrl-alt-y", action: "smoke" }]);

    // `window` members. The reads are called; the mutations are only probed,
    // because zooming a test window is not a breadth check.
    for (const name of [
      "rem_size", "line_height", "viewport_size", "bounds", "mouse_position",
      "appearance", "is_window_active", "is_fullscreen", "is_maximized",
      "set_rem_size", "refresh", "focus_next", "focus_prev",
      "activate_window", "minimize_window", "zoom_window", "toggle_fullscreen",
      "dispatch_action",
    ]) {
      if (typeof window[name] !== "function") this.missing.push(`window.${name}`);
    }
    for (const read of [
      "rem_size", "line_height", "viewport_size", "bounds", "mouse_position",
      "appearance", "is_window_active", "is_fullscreen", "is_maximized",
    ]) {
      if (window[read]() === undefined) this.missing.push(`window.${read}() answered nothing`);
    }

    // The calendar handle's own surface.
    for (const name of [
      "month_days", "year", "month", "today", "value", "set_value",
      "next_month", "prev_month", "on", "release",
    ]) {
      if (typeof this.calendar[name] !== "function") this.missing.push(`CalendarState.${name}`);
    }
    this.calendar.on("change", () => {});
  }

  render(_cx) {
    // Every new element method, on one element, plus every new constructor.
    const probe = div()
      .on_key_down(() => {})
      .on_key_up(() => {})
      .on_mouse_down("left", () => {})
      .on_mouse_up("right", () => {})
      .on_mouse_down_out(() => {})
      .on_scroll_wheel(() => {})
      .on_action("smoke", () => {})
      .key_context("Smoke")
      .aria_level(2)
      .keep_mounted(true);

    const avatar = Avatar.new()
      .image(AvatarImage.new("a.png"))
      .fallback(AvatarFallback.new().child("AB"));

    const accordion = Accordion.new("acc").child(
      AccordionItem.new()
        .open(true)
        .header(AccordionHeader.new(AccordionTrigger.new("t").on_change(() => {})))
        .panel(AccordionPanel.new().child("body")),
    );

    const pager = Pagination.new("pager").child(
      div().child(`items=${pagination_items(2, 9, 5).length}`),
    );

    return v_flex()
      .child(probe)
      .child(avatar)
      .child(accordion)
      .child(pager)
      .child(div().child(`grid=${this.calendar.month_days()[0].length > 0}`))
      .child(div().child(`missing=[${this.missing.join(", ")}]`));
  }
}
"#;
    let view_type = runtime.load_source("smoke", source).expect("load");
    let runtime_for_view = Rc::clone(&runtime);
    let window = cx.add_window(move |window, cx| {
        let view = runtime_for_view
            .instantiate_view(&view_type, window, cx)
            .expect("instantiate");
        RootedScriptView(view)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));
    let view = window
        .root(&mut context)
        .expect("root view")
        .read_with(&context, |root, _| root.0.clone());

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("missing=[]"),
        "every documented name must be reachable under that name: {tree}"
    );
    assert!(
        tree.contains("items=5") && tree.contains("grid=true"),
        "the two calculations must answer something usable, not an empty list: {tree}"
    );
}
