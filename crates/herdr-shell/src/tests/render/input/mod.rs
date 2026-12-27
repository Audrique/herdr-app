mod focus;
mod keyboard;
mod pointer;
mod propagation;

#[gpui::test]
fn token_callbacks_release_the_input_with_its_view(cx: &mut gpui::TestAppContext) {
    use crate::tests::window::{blank_window, draw_view, isolated_runtime};

    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { Input, InputState } from "gpui-base";
export default class Field extends View {
  init() { this.state = InputState.new({ value: "field" }); }
  render() {
    return Input.new(this.state).w(200).h(32)
      .token(() => div().child("token"))
      .on_token_click(() => {})
      .on_token_hover(() => {});
  }
}
"#;
    let field = runtime.load_source("token-input.js", source).expect("load");
    let mut context = blank_window(cx);
    let view = context
        .update(|window, cx| runtime.instantiate_view(&field, window, cx))
        .expect("instantiate");
    draw_view(&mut context, &view);
    let input = runtime.entities().first_input().expect("input").downgrade();
    drop(view);
    runtime.entities().clear();
    context.update(|window, cx| window.draw(cx).clear(cx));
    context.run_until_parked();
    assert!(
        input.upgrade().is_none(),
        "token presentation retained its owner"
    );
}
