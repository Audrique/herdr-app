//! Exercise dock scripts in a mounted window. Read the script's own report
//! after GPUI has processed the frame, including commands on cached elements.
use crate::{
    Policy,
    tests::window::{Probe, RootedScriptView, isolated_runtime, snapshot_text},
};
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px, size};
use std::time::Duration;

fn workspace(cx: &mut TestAppContext, source: &str) -> Probe {
    let runtime = isolated_runtime(cx);
    let window = cx.add_window(|window, cx| {
        let view = runtime
            .load_view(Policy::new(), window, cx, || {
                runtime.load_source("dock.js", source)
            })
            .expect("mount dock");
        RootedScriptView(view)
    });
    let view = cx.update(|cx| window.root(cx).unwrap().read(cx).0.clone());
    let context = VisualTestContext::from_window(window.into(), cx);
    context.simulate_resize(size(px(800.), px(600.)));
    Probe {
        runtime,
        view,
        context,
    }
}

fn frame(probe: &mut Probe) -> String {
    probe.context.run_until_parked();
    probe.context.update(|window, cx| window.draw(cx).clear(cx));
    snapshot_text(&mut probe.context, &probe.view)
}

fn after_restore(probe: &mut Probe) -> String {
    probe.context.run_until_parked();
    probe
        .context
        .executor()
        .advance_clock(Duration::from_millis(10));
    frame(probe);
    frame(probe)
}

fn tabs(cx: &mut TestAppContext, empty: bool) -> Probe {
    const WORKSPACE: &str = r#"
import { View, div } from "gpui-kit";
import { v_flex, h_flex, DockArea, dock_area } from "gpui-base";

class Inbox extends View {
  init(props) { this.label = props?.label ?? "?"; }
  serialize() { return { label: this.label }; }
  deserialize(data) { this.label = data.label; }
  render() { return div().child("panel:" + this.label); }
}

export default class Workspace extends View {
  init(_props, cx) {
    DockArea.register_panel("inbox", Inbox);
    this.dock = DockArea.new("workspace");
    this.dock.add_panel(cx.new(Inbox, { label: "one" }), { name: "inbox" });
    this.dock.add_panel(cx.new(Inbox, { label: "two" }), { name: "inbox" });
    this.dock.on("layout_changed", (cx) => cx.notify());
  }

  report() {
    return this.dock
      .panels()
      .map((panel) => panel.name + "@" + panel.index + (panel.active ? "*" : ""))
      .join(",");
  }

  render() {
    return v_flex()
      .size_full()
      .child(div().h(10).child("panels: " + this.report()))
      .child(
        dock_area(this.dock)
          .flex_1()
          .tab_bar((group) => empty ? null :
            h_flex()
              .h(30)
              .children(
                group.tabs.map((tab) =>
                  div()
                    .id("tab-" + tab.id)
                    .w(80)
                    .h(30)
                    .select_tab(group, tab.index)
                    .child(tab.active ? "*" : "-"),
                ),
              ),
          ),
      );
  }
}
"#;
    workspace(cx, &format!("const empty = {empty};\n{WORKSPACE}"))
}

#[gpui::test]
fn a_script_dock_holds_the_panels_it_was_given(cx: &mut TestAppContext) {
    let mut probe = tabs(cx, false);
    let tree = frame(&mut probe);
    assert!(
        tree.contains("dock_area"),
        "the area is one described node: {tree}"
    );
    assert!(
        tree.contains(":tab_bar(fn)"),
        "the chrome handler is recorded on it: {tree}"
    );
    assert!(
        tree.contains("panels: shell:app/inbox@0,shell:app/inbox@1*"),
        "two panels in one group, the last added displayed, both namespaced: {tree}"
    );
}

#[gpui::test]
fn clicking_a_tab_the_chrome_drew_selects_it(cx: &mut TestAppContext) {
    let mut probe = tabs(cx, false);
    frame(&mut probe);
    let before = frame(&mut probe);
    let before_change = probe.runtime.read_metrics().frame_script_calls();
    assert!(
        before.contains("panels: shell:app/inbox@0,shell:app/inbox@1*"),
        "the second tab starts displayed: {before}"
    );

    probe
        .context
        .simulate_click(point(px(40.), px(20.)), Modifiers::default());
    let tree = frame(&mut probe);
    assert!(
        probe.runtime.read_metrics().frame_script_calls() > before_change,
        "changing the active tab invalidates the cached tab-bar payload"
    );
    assert!(
        tree.contains("panels: shell:app/inbox@0*,shell:app/inbox@1"),
        "the clicked tab became the displayed one: {tree}"
    );
}

#[gpui::test]
fn unchanged_dock_chrome_caches_both_an_element_and_null(cx: &mut TestAppContext) {
    for empty in [true, false] {
        let mut probe = tabs(cx, empty);
        frame(&mut probe);
        let calls = probe.runtime.read_metrics().frame_script_calls();
        assert!(calls > 0, "the handler must be called on the first frame");
        for _ in 0..5 {
            frame(&mut probe);
        }
        assert_eq!(
            probe.runtime.read_metrics().frame_script_calls(),
            calls,
            "a successful empty answer is cached too"
        );
    }
}

#[gpui::test]
fn a_dock_area_obeys_the_retained_entity_limit(cx: &mut TestAppContext) {
    const SOURCE: &str = r#"
import { View, div } from "gpui-kit";
import { DockArea } from "gpui-base";

export default class Probe extends View {
  init(_props, cx) {
    this.handles = [];
    this.thrown = "nothing";
    try {
      for (;;) this.handles.push(cx.focus_handle());
    } catch (error) {
      this.filled = error.constructor.name;
    }
    try {
      DockArea.new("overflow");
    } catch (error) {
      this.thrown = error.constructor.name + ":" + error.message;
    }
  }

  render() { return div().child("filled:" + this.filled + " thrown:" + this.thrown); }
}
"#;
    let mut probe = workspace(cx, SOURCE);
    let tree = frame(&mut probe);
    assert!(
        tree.contains("filled:RangeError"),
        "filling the store has to refuse rather than grow: {tree}"
    );
    assert!(
        tree.contains("thrown:RangeError") && tree.contains("retained entity limit"),
        "a full store refuses DockArea.new with the same error: {tree}"
    );
}

#[gpui::test]
fn a_layout_round_trips_through_the_registry(cx: &mut TestAppContext) {
    const SOURCE: &str = r#"
import { View, div } from "gpui-kit";
import { v_flex, DockArea, dock_area } from "gpui-base";

const restored = [];

class Inbox extends View {
  init(props) { this.label = props?.label ?? "?"; }
  serialize() { return { label: this.label }; }
  deserialize(data) {
    this.label = data.label;
    restored.push(data.label);
  }
  render() { return div().child("panel:" + this.label); }
}

export default class Workspace extends View {
  init(_props, cx) {
    DockArea.register_panel("inbox", Inbox);
    this.dock = DockArea.new("workspace");
    this.dock.add_panel(cx.new(Inbox, { label: "saved" }), { name: "inbox" });
    this.saved = "";
    this.trouble = "";
    this.dock.on("layout_changed", (cx) => cx.notify());
    cx.timer.after(10, () => {
      try {
        this.saved = JSON.stringify(this.dock.dump());
        this.dock.load(JSON.parse(this.saved));
      } catch (error) {
        this.trouble = String(error);
      }
    });
  }

  render() {
    return v_flex()
      .size_full()
      .child(div().h(10).child("saved: " + this.saved))
      .child(div().h(10).child("count: " + this.dock.panels().length))
      .child(div().h(10).child("restored: " + restored.join(",")))
      .child(div().child("resaved: " + (restored.length && JSON.stringify(this.dock.dump()) === this.saved)))
      .child(div().h(10).child("trouble: " + this.trouble))
      .child(dock_area(this.dock).flex_1());
  }
}
"#;
    let mut probe = workspace(cx, SOURCE);
    // Both mounts call their panel "inbox". A later registration must not
    // intercept a saved layout while the first mount is still active.
    let _other = Probe::in_runtime(
        cx,
        probe.runtime.clone(),
        "other-dock.js",
        r#"
          import { View } from "gpui-kit";
          import { DockArea } from "gpui-base";
          export default class Other extends View {
            init() {
              DockArea.register_panel("inbox", class OtherPanel extends View {
                deserialize() { throw new Error("received another copy's data"); }
                render() { return "other"; }
              });
            }
            render() { return "registered"; }
          }
        "#,
        crate::Policy::new(),
    );
    let tree = after_restore(&mut probe);
    assert!(
        tree.contains("shell:app/inbox"),
        "the panel is filed under its namespaced name: {tree}"
    );
    assert!(
        tree.contains("label"),
        "the panel's own serialize() payload rode along: {tree}"
    );
    assert!(
        tree.contains("count: 1"),
        "the reload replaced the panel rather than adding a second: {tree}"
    );
    assert!(
        tree.contains(r#"text "restored: saved""#) && tree.contains("resaved: true"),
        "the rebuilt panel was handed exactly what serialize() wrote: {tree}"
    );
    assert!(
        tree.contains(r#"text "trouble: ""#),
        "the round trip raised nothing: {tree}"
    );
}

#[gpui::test]
fn a_panel_with_no_registered_class_still_docks(cx: &mut TestAppContext) {
    const SOURCE: &str = r#"
import { View, div } from "gpui-kit";
import { v_flex, DockArea, dock_area } from "gpui-base";

class Scratch extends View {
  render() { return div().child("scratch"); }
}

export default class Workspace extends View {
  init(_props, cx) {
    this.dock = DockArea.new("workspace");
    this.dock.add_panel(cx.new(Scratch), { name: "scratch", placement: "bottom", size: 120, closable: false, zoomable: false, visible: false });
  }

  render() {
    return v_flex()
      .size_full()
      .child(div().h(10).child("bottom: " + this.dock.has_dock("bottom") + " open: " + this.dock.is_dock_open("bottom")))
      .child(div().child("flags: " + this.dock.panels().map(p => [p.closable,p.zoomable,p.visible].join("/"))))
      .child(dock_area(this.dock).flex_1());
  }
}
"#;
    let mut probe = workspace(cx, SOURCE);
    let tree = frame(&mut probe);
    assert!(
        tree.contains("bottom: true open: true") && tree.contains("flags: false/false/false"),
        "a panel placed in a dock creates it, open: {tree}"
    );
}

#[gpui::test]
fn a_dock_chrome_places_the_content_it_was_given(cx: &mut TestAppContext) {
    const SOURCE: &str = r#"
import { View, div } from "gpui-kit";
import { v_flex, DockArea, dock_area, dock_content } from "gpui-base";

class Scratch extends View {
  render() { return div().child("scratch"); }
}

export default class Workspace extends View {
  init(_props, cx) {
    this.dock = DockArea.new("workspace");
    this.dock.add_panel(cx.new(Scratch), { name: "scratch", placement: "left", size: 200 });
    this.dock.on("layout_changed", (cx) => cx.notify());
  }

  render() {
    return v_flex()
      .size_full()
      .child(div().h(10).child("size: " + Math.round(this.dock.dock_size("left")) + " open: " + this.dock.is_dock_open("left")))
      .child(
        dock_area(this.dock)
          .flex_1()
          .dock((dock) =>
            v_flex()
              .size_full()
              .child(div().id("collapse").h(20).toggle_dock(dock).child("v"))
              .child(dock_content().flex_1()),
          ),
      );
  }
}
"#;
    let mut probe = workspace(cx, SOURCE);
    let tree = frame(&mut probe);
    assert!(
        tree.contains("size: 200 open: true"),
        "the dock kept the size it was given: {tree}"
    );
    assert!(
        tree.contains(":dock(fn)"),
        "the dock chrome handler is recorded: {tree}"
    );

    // A cached element must resolve its command against this frame's context.
    frame(&mut probe);
    probe
        .context
        .simulate_click(point(px(60.), px(20.)), Modifiers::default());
    let closed = frame(&mut probe);
    assert!(
        closed.contains("open: false"),
        "a command replayed from the cached chrome has to reach base: {closed}"
    );
}

#[gpui::test]
fn changing_the_layout_from_render_is_refused(cx: &mut TestAppContext) {
    const SOURCE: &str = r#"
import { View, div } from "gpui-kit";
import { DockArea, dock_area } from "gpui-base";

export default class Workspace extends View {
  init() { this.dock = DockArea.new("workspace"); }
  render() {
    this.dock.set_locked(true);
    return dock_area(this.dock).size_full();
  }
}
"#;
    let mut probe = workspace(cx, SOURCE);
    frame(&mut probe);
    let failure = probe
        .context
        .update(|_, cx| probe.view.read(cx).build_error().map(str::to_owned));
    assert!(
        failure.is_some_and(|message| message.contains("set_locked")
            && message.contains("cannot run during render")),
        "a layout change from render is refused where it was written"
    );
}

#[gpui::test]
fn dock_arguments_are_validated_before_narrowing(cx: &mut TestAppContext) {
    const SOURCE: &str = r#"
import { View, div } from "gpui-kit";
import { DockArea } from "gpui-base";

class Panel extends View { render() { return div(); } }

export default class Probe extends View {
  init(_props, cx) {
    this.refused = [];
    const reject = (name, body) => {
      try { body(); } catch (error) { this.refused.push(name + ":" + error.name); }
    };

    reject("version", () => DockArea.new("bad", { version: 1.5 }));
    this.dock = DockArea.new("good", { version: 0 });
    reject("panel-id", () => this.dock.remove_panel(1.5));
    reject("size", () => this.dock.set_dock_size("left", Number.NaN));
    reject("panel-size", () => this.dock.add_panel(cx.new(Panel), { name: "bad-size", size: -1 }));
    reject("bounds-x", () => this.dock.add_panel(cx.new(Panel), {
      name: "bad-x", bounds: { x: Number.POSITIVE_INFINITY, y: 0, width: 10, height: 10 },
    }));
    reject("bounds-width", () => this.dock.add_panel(cx.new(Panel), {
      name: "bad-width", bounds: { x: 0, y: 0, width: -1, height: 10 },
    }));
    reject("name", () => this.dock.add_panel(cx.new(Panel), { name: "" }));
    reject("class", () => DockArea.register_panel("bad-class", function NotAView() {}));
  }

  render() { return div().child("refused:" + this.refused.join(",")); }
}
"#;

    let mut probe = workspace(cx, SOURCE);
    let tree = frame(&mut probe);
    for expected in [
        "version:TypeError",
        "panel-id:TypeError",
        "size:TypeError",
        "panel-size:RangeError",
        "bounds-x:TypeError",
        "bounds-width:RangeError",
        "name:TypeError",
        "class:TypeError",
    ] {
        assert!(
            tree.contains(expected),
            "{expected} was not refused: {tree}"
        );
    }
}

#[gpui::test]
fn programmatic_dock_size_change_reaches_persistence_subscriber(cx: &mut TestAppContext) {
    const SOURCE: &str = r#"
import { View, div } from "gpui-kit";
import { DockArea } from "gpui-base";

class Panel extends View { render() { return div(); } }

export default class Probe extends View {
  init(_props, cx) {
    this.events = 0;
    this.changed = false;
    this.dock = DockArea.new("events");
    this.dock.on("layout_changed", (cx) => {
      this.events += 1;
      if (!this.changed) {
        this.changed = true;
        this.dock.set_dock_size("left", 333);
      }
      cx.notify();
    });
    this.dock.add_panel(cx.new(Panel), { name: "panel", placement: "left", size: 200 });
  }

  render() {
    return div().child("events:" + this.events + " size:" + this.dock.dock_size("left"));
  }
}
"#;

    let mut probe = workspace(cx, SOURCE);
    let tree = frame(&mut probe);
    assert!(
        tree.contains("events:2 size:333"),
        "the size edit must emit the event persistence listens to: {tree}"
    );
}

#[gpui::test]
fn loading_preserves_a_failed_panel_and_a_panel_without_serialize(cx: &mut TestAppContext) {
    let mut probe = workspace(
        cx,
        r#"
import { View, div } from "gpui-kit";
import { DockArea, dock_area } from "gpui-base";

let restored = 0, failed = 0;
class Drafts extends View {
  serialize() { return { filter: "all", sort: 2 }; }
  render() { return div(); }
}
class Unavailable extends View {
  init() { failed++; throw new Error("offline"); }
}
class Status extends View {
  deserialize() { restored++; }
  render() { return div(); }
}

export default class Workspace extends View {
  init(_,cx) {
    DockArea.register_panel("drafts",Drafts);
    DockArea.register_panel("status",Status);
    this.dock = DockArea.new("mail");
    this.dock.on("layout_changed", cx => cx.notify());
    this.dock.add_panel(cx.new(Drafts), { name:"drafts" });
    this.dock.add_panel(cx.new(Status), { name:"status", placement:"bottom" });
    cx.timer.after(10, () => {
      DockArea.register_panel("drafts",Unavailable);
      this.dock.load(this.dock.dump());
    });
  }
  render() {
    const positions = this.dock.panels().map(p => p.name + "@" + p.placement).join(",");
    return div().child("failed:" + failed + ",restored:" + restored)
      .child(positions)
      .child(JSON.stringify(this.dock.dump()))
      .child(dock_area(this.dock));
  }
}
"#,
    );
    let tree = after_restore(&mut probe);
    assert!(tree.contains("failed:1,restored:0"), "{tree}");
    assert!(
        tree.contains("shell:app/drafts@center,shell:app/status@bottom"),
        "{tree}"
    );
    assert!(
        tree.contains("filter") && tree.contains("all") && tree.contains("sort"),
        "{tree}"
    );
}
