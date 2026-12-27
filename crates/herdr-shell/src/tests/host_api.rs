//! Exercise host APIs through the values a mounted view actually paints.
use crate::{Capabilities, HostError, HostModule, HostValue, Policy, tests::window::Probe};
use gpui::TestAppContext;

const CLIPBOARD_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Probe extends View {
  init(_props, cx) {
    cx.write_to_clipboard("written by JavaScript");
    this.value = cx.read_from_clipboard();
  }
  render() { return v_flex().child(this.value); }
}
"#;

const CANCELLED_TIMER_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Probe extends View {
  init(_props, cx) {
    this.fired = false;
    this.timer = cx.timer.after(0, () => { this.fired = true; });
    this.timer.cancel();
  }
  render() {
    return v_flex().child(`${this.timer.is_done()}|${this.fired}`);
  }
}
"#;

const OTHER_MOUNT: &str = r#"
import { View } from "gpui-kit";
import { v_flex } from "gpui-base";
export default class Probe extends View {
  render(cx) {
    try {
      return v_flex().child(`answer:${globalThis.savedIncrement(41)}`);
    } catch (error) {
      return v_flex().child(`refused:${error.message}`);
    }
  }
}
"#;

const ASYNC_MODULE_PROBE: &str = r#"
import { View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { double, refuse } from "slow";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      const answer = await double(21);
      let refusal = "none";
      try {
        await refuse("nope");
      } catch (error) {
        refusal = error.message;
      }
      this.state = `answer:${answer}|refused:${refusal}`;
      cx.notify();
    });
  }

  render() {
    return v_flex().child(this.state);
  }
}
"#;

const HOST_MODULE_PROBE: &str = r#"
import { View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { increment, __host_function as initial } from "calculator";

export default class Probe extends View {
  init() { globalThis.savedIncrement = increment; this.answer = increment(initial()); }
  render(cx) { return v_flex().child(`answer:${this.answer}`); }
}
"#;

#[gpui::test]
fn javascript_round_trips_text_through_the_host_clipboard(cx: &mut TestAppContext) {
    let policy = Policy::new().with_capabilities(
        Capabilities::new()
            .clipboard_read(true)
            .clipboard_write(true),
    );
    let rendered = Probe::new(cx, "clipboard.js", CLIPBOARD_PROBE, policy).draw();
    assert!(rendered.contains("written by JavaScript"), "{rendered}");
}

#[gpui::test]
fn cancelling_a_javascript_timer_prevents_its_callback(cx: &mut TestAppContext) {
    let rendered = Probe::new(
        cx,
        "cancelled-cx.timer.js",
        CANCELLED_TIMER_PROBE,
        Policy::new(),
    )
    .settle();
    assert!(rendered.contains("true|false"), "{rendered}");
}

fn calculator() -> Policy {
    Policy::new()
        .with_host_module(
            HostModule::new("calculator")
                .function("__host_function", |_| Ok(HostValue::from(41)))
                .function("increment", |arguments| {
                    Ok(HostValue::from(arguments.number(0)? + 1.))
                }),
        )
        .unwrap()
}

#[gpui::test]
fn javascript_awaits_an_asynchronous_host_function(cx: &mut TestAppContext) {
    let policy = Policy::new()
        .with_host_module(
            HostModule::new("slow")
                .async_function("double", |arguments| {
                    let value = arguments.number(0)?;
                    Ok(async move { Ok(HostValue::from(value * 2.)) })
                })
                // A failure inside the future rejects the promise, so the script
                // catches it the way it catches any other async refusal.
                .async_function("refuse", |arguments| {
                    let reason = arguments.string(0)?.to_owned();
                    Ok(async move { Err(HostError::new(format!("refused: {reason}"))) })
                }),
        )
        .expect("`slow` is not a reserved name");

    let mut probe = Probe::new(cx, "async.js", ASYNC_MODULE_PROBE, policy);
    assert!(
        probe.draw().contains("pending"),
        "the call answered before it was awaited"
    );
    let rendered = probe.settle();
    assert!(
        rendered.contains("answer:42"),
        "the promise did not resolve with the future's value: {rendered}"
    );
    assert!(
        rendered.contains("refused: nope"),
        "a failing future did not reject its promise: {rendered}"
    );
}

#[gpui::test]
fn an_imported_function_checks_the_calling_mounts_grant(cx: &mut TestAppContext) {
    let mut owner = Probe::new(cx, "host_module.js", HOST_MODULE_PROBE, calculator());
    assert!(owner.draw().contains("answer:42"));
    let rendered = Probe::in_runtime(
        cx,
        owner.runtime.clone(),
        "other.js",
        OTHER_MOUNT,
        Policy::new(),
    )
    .draw();
    assert!(
        rendered.contains("refused:") && rendered.contains("registered none"),
        "another mount used the imported function: {rendered}"
    );
}
