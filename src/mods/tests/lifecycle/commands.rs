use super::*;

#[gpui::test]
fn mod_run_rejects_unknown_arguments_before_queueing_a_command(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { run } from "herdr";
import { note } from "fixture";
export default class extends View {
  init() {
    for (const [name, args] of [["space.close", {space: "X", confirmed: true}], ["terminal.kill", {id: "X"}]]) {
      try { run(name, args); note("accepted invalid command"); }
      catch (error) { note(String(error)); }
    }
  }
  render() { return div(); }
}"#,
    );
    let (policy, seen) = record_notes(copy_policy("test").1);
    let (_runtime, _window, _root) = load_fixture(cx, fixture.path(), policy);
    let seen = seen.borrow();
    assert_eq!(seen.len(), 2);
    assert!(
        seen[0].contains("space.close: unknown argument(s): space; valid arguments: id, confirmed"),
        "{}",
        seen[0]
    );
    assert!(
        seen[1].contains("terminal.kill: unknown argument(s): id; valid arguments: terminal"),
        "{}",
        seen[1]
    );
}

#[gpui::test]
fn focus_command_lets_a_mod_take_arrow_keys(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { nextCommand } from "herdr";
import { note } from "fixture";
export default class extends View {
  init(_props, cx) {
    this.handle = cx.focus_handle();
    cx.spawn(async (cx) => {
      for (;;) {
        const command = await nextCommand();
        if (command === "focus") { this.handle.focus(); note(command); }
        cx.notify();
      }
    });
  }
  render() {
    return div().size_full().track_focus(this.handle)
      .on_key_down((e, cx) => { note(e.key); cx.stop_propagation(); });
  }
}"#,
    );
    let (target, policy) = copy_policy("focus-test");
    let (policy, notes) = record_notes(policy);
    let window = script_window(cx, fixture.path(), policy);
    let mut visual = VisualTestContext::from_window(*window.deref(), cx);
    visual.run_until_parked();
    assert!(target.send("focus"));
    visual.run_until_parked();
    visual.update(|window, cx| window.draw(cx).clear(cx));
    visual.simulate_keystrokes("down up");
    visual.run_until_parked();
    assert_eq!(*notes.borrow(), vec!["focus", "down", "up"]);
}

#[gpui::test]
fn checking_belongs_to_the_host_even_when_a_live_copy_shares_its_runtime(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { checking } from "herdr";
import { note } from "fixture";
export default class extends View {
  init() { note(String(checking())); }
  render() { return div(); }
}"#,
    );
    let (live, live_notes) = record_notes(copy_policy("test").1);
    let (runtime, window, root) = load_fixture(cx, fixture.path(), live);
    let (check, check_notes) = record_notes(crate::mods::host::check_policy());
    let source = herdr_shell::ApplicationSource::open(fixture.path()).unwrap();
    let checking = cx.add_window(|_, _| Empty);
    checking
        .update(cx, |_, window, cx| {
            runtime.check(source, check, window, cx).unwrap()
        })
        .unwrap();
    window
        .update(cx, |_, window, cx| {
            runtime.reload_now(&root, window, cx).unwrap()
        })
        .unwrap();
    assert_eq!(*live_notes.borrow(), ["false", "false"]);
    assert_eq!(*check_notes.borrow(), ["true"]);
}

#[gpui::test]
fn only_the_live_anchor_can_request_fullscreen_before_the_next_key(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    shared_store::use_memory();
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { setShared, whistleInputMode } from "herdr";
export default class extends View {
  init() {
    whistleInputMode(true);
    const state = { v: 1, enabled: true, mode: "whistle" };
    setShared("whistle", { ...state, fullscreen: { kind: "pane", id: "p", tab: "t" } });
    setShared("whistle", state);
  }
  render() { return div(); }
}"#,
    );
    let (host, incoming) = WindowHost::channel(Default::default());
    let view = Instance {
        name: "anchor".into(),
        props: Value::Null,
    };
    let (active, policy) = host.bind_copy(&view);
    let (passive, other) = host.bind_copy(&view);
    host.keyboard.select(Some(active.id));
    let (_passive, effects) = host.dispatch(passive.id, Value::Null, || {
        load_fixture(cx, fixture.path(), other)
    });
    assert!(effects.is_empty());
    let (_active, effects) = host.dispatch(active.id, Value::Null, || {
        load_fixture(cx, fixture.path(), policy)
    });
    let [
        Request::WhistleFullscreen {
            anchor,
            generation: enter,
            target: Some(target),
        },
        Request::WhistleFullscreen {
            anchor: released,
            generation: exit,
            target: None,
        },
    ] = effects.as_slice()
    else {
        panic!("expected fullscreen and release from the live anchor");
    };
    assert_eq!(*anchor, active.id);
    assert_eq!(anchor, released);
    assert_eq!(target["id"], "p");
    // Deliver Escape before the queued fullscreen publication.
    assert!(host.current_presentation(*released, *exit));
    assert!(!host.current_presentation(*anchor, *enter));
    host.keyboard.select(Some(passive.id));
    assert!(!host.current_presentation(*released, *exit));
    assert!(incoming.is_empty());
}

#[gpui::test]
fn the_selected_anchor_controls_the_keyboard_and_preserves_command_order(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { whistleInputMode, whistlePaneNavigation, run, openOverlay, closeOverlay } from "herdr";
import { note } from "fixture";
export default class extends View {
  init() {
    const mode = whistleInputMode(true);
    note(String(mode));
    if (mode === "whistle") {
      run("pane.focus", {pane: whistlePaneNavigation().pane});
      closeOverlay(openOverlay({mod: "nix-space-edit"}));
    }
  }
  render() { return div(); }
}"#,
    );
    let whistle = WindowHost::channel(Default::default()).0;
    let (target, policy) = whistle.bind_copy(&Instance {
        name: "anchor".into(),
        props: Value::Null,
    });
    let (policy, notes) = record_notes(policy);
    whistle.keyboard.select(Some(target.id));
    let ((runtime, window, root), effects) =
        whistle.dispatch(target.id, json!({"pane":"selected"}), || {
            load_fixture(cx, fixture.path(), policy)
        });
    assert!(matches!(effects.as_slice(), [
        Request::Run { name, args },
        Request::OpenOverlay { id, .. },
        Request::CloseOverlay { id: closed },
    ] if name == "pane.focus" && args["pane"] == "selected" && closed == id));
    whistle.keyboard.select(Some(target.id));
    assert!(whistle.keyboard.navigating());
    whistle.keyboard.select(Some(target.id + 1));
    window
        .update(cx, |_, window, cx| {
            runtime.reload_now(&root, window, cx).unwrap()
        })
        .unwrap();
    assert_eq!(*notes.borrow(), ["whistle", "null"]);
    assert!(!whistle.keyboard.navigating());
}
