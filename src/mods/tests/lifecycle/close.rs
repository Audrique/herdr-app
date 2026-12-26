use super::*;

#[gpui::test]
fn close_is_once_and_awaits_its_promise(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { note } from "fixture";
export default class extends View {
  close(cx) {
    note("start");
    return Promise.resolve().then(() => { note("done"); cx.notify(); });
  }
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
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    let root = window
        .update(cx, |_, window, cx| {
            runtime.try_load(fixture.path(), window, cx).unwrap()
        })
        .unwrap();
    window
        .update(cx, |_, window, cx| {
            let deadline = Instant::now() + Duration::from_millis(250);
            runtime.close(&root, deadline, window, cx).detach();
            runtime.close(&root, deadline, window, cx).detach();
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(*seen.borrow(), ["start", "done"]);
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
}

#[gpui::test]
fn close_starts_native_work_before_releasing_the_copy(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { start } from "fixture";
export default class extends View {
  close() { start(); }
  render() { return div(); }
}"#,
    );
    let started = Rc::new(Cell::new(false));
    let call = started.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_host_module(
                HostModule::new("fixture").async_function("start", move |_| {
                    call.set(true);
                    // Starting native work must not depend on its promise settling.
                    Ok(std::future::pending::<herdr_shell::HostResult>())
                }),
            )
            .unwrap(),
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    let root = window
        .update(cx, |_, window, cx| {
            runtime.try_load(fixture.path(), window, cx).unwrap()
        })
        .unwrap();
    window
        .update(cx, |_, window, cx| {
            runtime
                .close(
                    &root,
                    Instant::now() + Duration::from_millis(250),
                    window,
                    cx,
                )
                .detach()
        })
        .unwrap();
    drop(root);
    cx.run_until_parked();
    assert!(started.get());
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
}

#[gpui::test]
fn final_close_pumps_native_awaits_before_the_window_goes(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { wait, note } from "fixture";
export default class extends View {
  async close(cx) { await cx.sleep(1); await wait(); note(); await wait(); note(); }
  render() { return div(); }
}"#,
    );
    let completed = Rc::new(Cell::new(0));
    let calls = completed.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_host_module(
                HostModule::new("fixture")
                    .async_function("wait", |_| {
                        Ok(async {
                            std::thread::sleep(Duration::from_millis(10));
                            Ok(HostValue::Null)
                        })
                    })
                    .function("note", move |_| {
                        calls.set(calls.get() + 1);
                        Ok(HostValue::Null)
                    }),
            )
            .unwrap(),
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    let root = window
        .update(cx, |_, window, cx| {
            runtime.try_load(fixture.path(), window, cx).unwrap()
        })
        .unwrap();
    window
        .update(cx, |_, window, cx| {
            // Each native await runs on its own thread; on a loaded runner that took up to 205ms for the
            // whole close. The deadline only bounds a hang, and the pump returns as soon as both finish.
            runtime.close_now(&root, Instant::now() + Duration::from_secs(5), window, cx);
            assert_eq!(
                completed.get(),
                2,
                "both native awaits must finish before window destruction"
            );
            window.remove_window();
        })
        .unwrap();
}

#[gpui::test]
fn final_close_stops_waiting_at_its_deadline(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { wait } from "fixture";
export default class extends View {
  async close() { await wait(); }
  render() { return div(); }
}"#,
    );
    herdr_shell::policy::set_default(
        Policy::new()
            .with_host_module(HostModule::new("fixture").async_function("wait", |_| {
                Ok(std::future::pending::<herdr_shell::HostResult>())
            }))
            .unwrap(),
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    let root = window
        .update(cx, |_, window, cx| {
            runtime.try_load(fixture.path(), window, cx).unwrap()
        })
        .unwrap();
    let start = Instant::now();
    window
        .update(cx, |_, window, cx| {
            runtime.close_now(&root, start + Duration::from_millis(15), window, cx);
            window.remove_window();
        })
        .unwrap();
    assert!(start.elapsed() < Duration::from_millis(200));
}

#[gpui::test]
fn close_interrupts_a_synchronous_loop_at_the_shared_deadline(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
export default class extends View {
  close() { while (true) {} }
  render() { return div(); }
}"#,
    );
    herdr_shell::policy::set_default(Policy::new());
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    let root = window
        .update(cx, |_, window, cx| {
            runtime.try_load(fixture.path(), window, cx).unwrap()
        })
        .unwrap();
    let start = Instant::now();
    window
        .update(cx, |_, window, cx| {
            runtime
                .close(&root, start + Duration::from_millis(15), window, cx)
                .detach()
        })
        .unwrap();
    assert!(start.elapsed() < Duration::from_millis(200));
    cx.run_until_parked();
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
}
