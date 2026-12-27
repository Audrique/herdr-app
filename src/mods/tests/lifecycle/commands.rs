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
    let seen = Rc::new(RefCell::new(Vec::new()));
    let calls = seen.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_host_module(module(
                Instance {
                    name: "test".into(),
                    props: Value::Null,
                },
                0,
            ))
            .unwrap()
            .with_host_module(HostModule::new("fixture").function("note", move |a| {
                calls.borrow_mut().push(a.string(0)?.to_owned());
                Ok(HostValue::Null)
            }))
            .unwrap(),
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    let _root = window
        .update(cx, |_, window, cx| {
            runtime.try_load(fixture.path(), window, cx).unwrap()
        })
        .unwrap();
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
    let notes = Rc::new(RefCell::new(Vec::new()));
    let calls = notes.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_host_module(module(
                Instance {
                    name: "focus-test".into(),
                    props: Value::Null,
                },
                42,
            ))
            .unwrap()
            .with_host_module(HostModule::new("fixture").function("note", move |a| {
                calls.borrow_mut().push(a.string(0)?.to_owned());
                Ok(HostValue::Null)
            }))
            .unwrap(),
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window =
        cx.add_window(|window, cx| Mounted(runtime.try_load(fixture.path(), window, cx).unwrap()));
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
fn herdr_checking_is_false_in_a_live_load(cx: &mut TestAppContext) {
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
    let seen = Rc::new(RefCell::new(Vec::new()));
    let calls = seen.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_host_module(module(
                Instance {
                    name: "test".into(),
                    props: Value::Null,
                },
                0,
            ))
            .unwrap()
            .with_host_module(HostModule::new("fixture").function("note", move |a| {
                calls.borrow_mut().push(a.string(0)?.to_owned());
                Ok(HostValue::Null)
            }))
            .unwrap(),
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    let _root = window
        .update(cx, |_, window, cx| {
            runtime.try_load(fixture.path(), window, cx).unwrap()
        })
        .unwrap();
    assert_eq!(*seen.borrow(), ["false"]);
}

#[gpui::test]
fn herdr_checking_is_true_while_a_check_loads_the_mod(cx: &mut TestAppContext) {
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
    let seen = Rc::new(RefCell::new(Vec::new()));
    let calls = seen.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_host_module(HostModule::new("fixture").function("note", move |a| {
                calls.borrow_mut().push(a.string(0)?.to_owned());
                Ok(HostValue::Null)
            }))
            .unwrap(),
    );
    check::install_policy();
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    let _root = window
        .update(cx, |_, window, cx| {
            runtime.try_load(fixture.path(), window, cx).unwrap()
        })
        .unwrap();
    assert_eq!(*seen.borrow(), ["true"]);
}
