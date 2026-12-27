use crate::ScriptView;
use crate::tests::render::{child_window, shell_window};
use crate::tests::window::{isolated_runtime, snapshot_text};
use gpui::TestAppContext;

/// The window answers its own measurements, and refuses to be changed mid-frame.
///
/// The measurements are asserted against the size the test window was actually
/// given, so a stub answering zero would fail. The refusal is asserted in the
/// same test because the two halves are one decision: reading during `render`
/// is the point, and writing during it is a frame arguing with itself.
#[gpui::test]
fn the_window_answers_its_measurements_and_refuses_changes_during_render(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Metrics extends View {
  render(_cx) {
    const viewport = window.viewport_size();
    const rem = window.rem_size();
    let refused = "no";
    try {
      window.set_rem_size(20);
    } catch (_) {
      refused = "yes";
    }
    return v_flex().child(
      div().child(
        `viewport=${viewport.width}x${viewport.height} rem=${rem} ` +
          `appearance=${window.appearance()} refused=${refused}`,
      ),
    );
  }
}
"#;
    let view_type = runtime.load_source("metrics", source).expect("load");
    let (view, mut context) = child_window(cx, &runtime, &view_type);
    context.update(|window, cx| window.draw(cx).clear(cx));

    let expected = context.update(|window, _| window.viewport_size());
    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains(&format!(
            "viewport={}x{}",
            f32::from(expected.width),
            f32::from(expected.height)
        )),
        "the viewport a script reads must be the one the window has: {tree}"
    );
    assert!(
        tree.contains("rem=16"),
        "the rem size must be the window's own, not a placeholder: {tree}"
    );
    assert!(
        tree.contains("appearance=light"),
        "the appearance must reduce to one of the two a script can draw for: {tree}"
    );
    assert!(
        tree.contains("refused=yes"),
        "changing the window from inside render() must be refused: {tree}"
    );
}

/// An overlay's content is a function, and what it closes over is another
/// view's state -- the only contract `open_dialog` can have, since it answers a
/// depth and not a handle. So the overlay has to rebuild from the script, not
/// from the description it was opened with: a dialog that looks up what
/// somebody typed would otherwise show the answer to nothing for as long as it
/// is open.
#[gpui::test]
fn a_dialog_rebuilds_from_the_state_it_closes_over(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Probe extends View {
  init(_props, cx) {
    this.answer = "pending";
    cx.timer.after(5, () => {
      window.open_dialog(() => v_flex().child(`dialog:${this.answer}`), {});
    });
    cx.timer.after(30, () => {
      this.answer = "settled";
      window.refresh();
    });
  }
  render() {
    return v_flex().child(`view:${this.answer}`);
  }
}
"#;
    let view_type = runtime
        .load_source("dialog-rebuild.js", source)
        .expect("load");
    let (root, context) = shell_window(cx, &runtime, &view_type);
    context
        .executor()
        .advance_clock(std::time::Duration::from_millis(10));
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let dialog = context
        .update(|_, cx| root.read(cx).topmost_dialog().cloned())
        .expect("the dialog the script opened")
        .downcast::<ScriptView>()
        .expect("a script dialog");
    let opened = snapshot_text(context, &dialog);
    assert!(opened.contains("dialog:pending"), "{opened}");

    // The state the closure reads moves, and nothing here is the dialog's own
    // view to notify -- `window.refresh()` is the call for exactly that.
    context
        .executor()
        .advance_clock(std::time::Duration::from_millis(20));
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let refreshed = snapshot_text(context, &dialog);
    assert!(
        refreshed.contains("dialog:settled"),
        "the dialog must rebuild from the state it closes over:\n{refreshed}"
    );
}
