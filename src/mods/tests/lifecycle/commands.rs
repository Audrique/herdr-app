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
    let (policy, seen) = record_notes(copy_policy("test", 0));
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
    let (policy, notes) = record_notes(copy_policy("focus-test", 42));
    let window = script_window(cx, fixture.path(), policy);
    let mut visual = VisualTestContext::from_window(*window.deref(), cx);
    visual.run_until_parked();
    set_shown_copies([42].into());
    assert!(send_command_to(42, "focus"));
    visual.run_until_parked();
    visual.update(|window, cx| window.draw(cx).clear(cx));
    visual.simulate_keystrokes("down up");
    visual.run_until_parked();
    assert_eq!(*notes.borrow(), vec!["focus", "down", "up"]);
    set_shown_copies(Default::default());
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
    let (live, live_notes) = record_notes(copy_policy("test", 1));
    let (runtime, window, root) = load_fixture(cx, fixture.path(), live);
    let (check, check_notes) = record_notes(ModHost::Check.policy());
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
    let whistle = Rc::new(Whistle::default());
    let owner = ModHost::Copy(
        Instance {
            name: "anchor".into(),
            props: Value::Null,
        },
        7,
        whistle.clone(),
    );
    let (policy, notes) = record_notes(owner.policy());
    whistle.keyboard.select(Some(7));
    let ((runtime, window, root), effects) =
        whistle.dispatch(7, json!({"pane":"selected"}), || {
            load_fixture(cx, fixture.path(), policy)
        });
    assert!(matches!(effects.as_slice(), [
        Request::Run { name, args },
        Request::OpenOverlay { id, .. },
        Request::CloseOverlay { id: closed },
    ] if name == "pane.focus" && args["pane"] == "selected" && closed == id));
    whistle.keyboard.select(Some(7));
    assert!(whistle.keyboard.navigating());
    whistle.keyboard.select(Some(8));
    window
        .update(cx, |_, window, cx| {
            runtime.reload_now(&root, window, cx).unwrap()
        })
        .unwrap();
    assert_eq!(*notes.borrow(), ["whistle", "null"]);
    assert!(!whistle.keyboard.navigating());
}
