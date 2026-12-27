use crate::ScriptView;
use crate::tests::window::{blank_window, draw_view, isolated_runtime};
use gpui::{AppContext as _, TestAppContext};

/// A logarithmic slider whose range reaches zero is a script mistake that base
/// asserts on — which would take the whole application down rather than report
/// anything. It has to arrive as a `TypeError`.
#[gpui::test]
fn a_logarithmic_slider_that_reaches_zero_is_refused_rather_than_asserted(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { SliderState } from "gpui-base";

export default class Gain extends View {
  init() { this.gain = SliderState.new({ min: 0, max: 1000, scale: "logarithmic" }); }
  render(cx) { return "unreachable"; }
}
"#;
    let view_type = runtime.load_source("gain", source).expect("load");
    let mut context = blank_window(cx);

    let Err(error) = context.update(|window, cx| runtime.instantiate(&view_type, window, cx))
    else {
        panic!("a logarithmic scale cannot start at zero");
    };
    assert!(
        error.to_string().contains("logarithmic"),
        "the error has to name what is wrong: {error}"
    );
}

/// JavaScript numbers are f64, while Base stores slider numbers as f32. A
/// finite f64 above f32::MAX must be rejected before narrowing; otherwise two
/// distinct logarithmic bounds both become infinity and Base asserts.
#[gpui::test]
fn a_slider_rejects_numbers_that_do_not_fit_its_native_representation(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { SliderState } from "gpui-base";

export default class Gain extends View {
  init() { this.gain = SliderState.new({ min: 1e100, max: 2e100, scale: "logarithmic" }); }
  render(cx) { return "unreachable"; }
}
"#;
    let view_type = runtime.load_source("huge-gain", source).expect("load");
    let mut context = blank_window(cx);

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        context.update(|window, cx| runtime.instantiate(&view_type, window, cx))
    }));
    let result = result.expect("a script number must not reach Base as infinity and panic");
    let error = result.expect_err("a number outside f32 must be a script error");
    assert!(
        error.to_string().contains("native slider"),
        "the error must explain the representable boundary: {error}"
    );
}

/// A slider is four parts the script composes, and one thing the script does
/// not do: compute where the value is.
///
/// The description carries no position at all — that is the assertion below —
/// because a drag never re-enters the VM. The value moves in the state, the
/// frame after reads it back, and a position described here would be the one
/// the last script render saw.
#[gpui::test]
fn a_slider_is_composed_by_the_script_and_positioned_by_the_shell(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { SliderState, Slider, SliderTrack, SliderIndicator, SliderThumb, v_flex } from "gpui-base";

export default class Volume extends View {
  init(_props, cx) {
    this.volume = SliderState.new({ min: 0, max: 100, step: 5, value: 40 });
    this.volume.on("change", (value, cx) => { this.latest = value; cx.notify(); });
  }
  render(cx) {
    return v_flex()
      .child(`${this.volume.value()} of ${this.volume.max_value()}`)
      .child(
        Slider.new(this.volume).child(
          SliderTrack.new(this.volume).flex().items_center().h(24).w_full().child(
            SliderIndicator.new(this.volume)
              .relative()
              .w_full()
              .h(6)
              .bg(`#e5e7eb`)
              .range_style((fill) => fill.bg(`#2563eb`))
              .child(SliderThumb.new(this.volume).size(16).bg(`#2563eb`)),
          ),
        ),
      );
  }
}
"#;
    let view_type = runtime.load_source("slider", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("Slider and its three parts must be supported components");

    for part in [
        "Slider #",
        "SliderTrack #",
        "SliderIndicator #",
        "SliderThumb #",
    ] {
        assert!(tree.contains(part), "missing {part}: {tree}");
    }
    assert!(
        tree.contains(":range_style("),
        "the fill is declared as a style, not described as an element: {tree}"
    );
    // The value reached the script, which is what makes a readout beside the
    // slider possible at all.
    assert!(
        tree.contains("40 of 100"),
        "the state must be readable: {tree}"
    );
    // And none of the geometry did. `left`, `bottom` and `absolute` are what a
    // script would have had to compute; finding one here would mean the thumb
    // is pinned to the value this render saw.
    for frozen in [".left[", ".bottom[", ".absolute"] {
        assert!(
            !tree.contains(frozen),
            "the description must carry no slider geometry, found `{frozen}`: {tree}"
        );
    }

    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime.clone(), object)));
    draw_view(&mut context, &view);
    let renders = runtime.metrics().read().script_renders();

    // The claim, end to end: a value changed outside the script repaints the
    // slider — new geometry, new announcement — without entering the VM.
    let state = runtime
        .entities()
        .first_slider()
        .expect("the script's slider state");
    context.update(|window, cx| {
        state.update(cx, |state, cx| state.set_value(80.0f32, window, cx));
    });
    draw_view(&mut context, &view);

    assert_eq!(
        runtime.metrics().read().script_renders(),
        renders,
        "moving a slider must repaint without re-entering the script"
    );
}

/// A `NumberInput` holds no state of its own: the value lives in the same
/// `InputState` a text field uses, and the step, the bounds and the mask are
/// set on that state rather than on the element. What the element carries is
/// the three slots — and all three have to survive into the description,
/// because base's step buttons are unstyled and its frame has no editor.
#[gpui::test]
fn a_number_input_carries_three_slots_over_a_plain_input_state(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { NumberInput, InputState, h_flex } from "gpui-base";

export default class Quantity extends View {
  init() {
    this.state = InputState.new({ value: "1" });
    this.state.set_step(1);
    this.state.set_min(0);
    this.state.set_max(10);
    this.stepped = null;
  }
  render(cx) {
    return NumberInput.new(this.state)
      .decrement_button(h_flex().w(20).child("-"))
      .increment_button(h_flex().w(20).child("+"))
      .input(h_flex().flex_1())
      .controls_right()
      .on_step((action, cx) => { this.stepped = action; cx.notify(); });
  }
}
"#;
    let view_type = runtime.load_source("quantity", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("NumberInput must be a supported component");

    assert!(tree.contains("NumberInput #"), "missing the root: {tree}");
    for slot in ["@input", "@decrement_button", "@increment_button"] {
        assert!(
            tree.contains(slot),
            "a slot element is rendered by the component and never as a child, so {slot} must \
             survive into the description: {tree}"
        );
    }
    assert!(
        tree.contains(":controls_right"),
        "where the buttons go is the script's choice, so it must be described: {tree}"
    );
    assert!(
        tree.contains(":on_step(fn)"),
        "stepping is reported back, so the handler must be described: {tree}"
    );

    // And it has to materialize. The two button slots are replayed onto a
    // `Button` the base layer builds rather than materialized into elements of
    // their own, so a mistake in that replay fails here rather than in a story.
    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime, object)));
    draw_view(&mut context, &view);
}
