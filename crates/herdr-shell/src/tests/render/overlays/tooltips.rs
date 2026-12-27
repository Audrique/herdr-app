use crate::ScriptView;
use crate::tests::render::render_error;
use crate::tests::window::isolated_runtime;
use gpui::{
    AppContext as _, Modifiers, ParentElement as _, TestAppContext, VisualTestContext, point, px,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// A tooltip is the one bound thing whose content outlives the render that
/// described it, so this walks the path rather than the description: a real
/// window with a `ShellRoot`, a real pointer resting on a real button, base's
/// own half-second delay, and the window's overlay reporting that something is
/// now up.
///
/// Base's `TooltipOverlay` exposes no reader for what it is showing, so what is
/// asserted is its notification — which it emits when the delayed show lands
/// and again when the grace period after the pointer leaves runs out, and at no
/// other time. A trigger that never reached the overlay produces neither.
#[gpui::test]
fn a_tooltip_reaches_the_window_overlay_after_the_pointer_rests(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex, Button } from "gpui-base";

export default class Toolbar extends View {
  render(cx) {
    return v_flex()
      .w(400)
      .h(400)
      .child(
        Button.new("save")
          .w(300)
          .h(40)
          .tooltip("Save the document")
          .child("Save"));
  }
}
"#;
    let view_type = runtime.load_source("toolbar.js", source).expect("load");
    let runtime_for_view = Rc::clone(&runtime);
    let (root, context) = cx.add_window_view(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        let view = cx.new(|_| ScriptView::new(runtime_for_view, object));
        crate::view::root::ShellRoot::new(view.into(), window, cx)
    });
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = context.update(|_, cx| {
        root.read(cx)
            .content()
            .clone()
            .downcast::<ScriptView>()
            .expect("the root was given a script view")
            .read(cx)
            .snapshot()
            .map(crate::RenderSnapshot::debug_tree)
            .unwrap_or_default()
    });
    assert!(
        tree.contains(r#":tooltip[Str("Save the document")]"#),
        "the label has to survive into the description: {tree}"
    );

    let overlay = context
        .update(crate::view::root::ShellRoot::tooltip_overlay)
        .expect("a ShellRoot owns its window's tooltip layer");
    let shows = Rc::new(Cell::new(0usize));
    let counter = Rc::clone(&shows);
    let _subscription =
        context.update(|_, cx| cx.observe(&overlay, move |_, _| counter.set(counter.get() + 1)));

    // On the button, and still nothing: the delay is what stops a tooltip
    // appearing under a pointer that was only passing over the toolbar.
    context.simulate_mouse_move(point(px(20.), px(20.)), None, Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(
        shows.get(),
        0,
        "a tooltip must not appear the instant it is hovered"
    );

    context
        .executor()
        .advance_clock(std::time::Duration::from_millis(600));
    context.run_until_parked();
    assert_eq!(
        shows.get(),
        1,
        "resting on the trigger must put the label up"
    );

    // And the layer actually renders what it was handed: the label view, the
    // positioner around it and the enter animation all run here.
    context.update(|window, cx| window.draw(cx).clear(cx));

    context.simulate_mouse_move(point(px(20.), px(300.)), None, Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    context
        .executor()
        .advance_clock(std::time::Duration::from_millis(400));
    context.run_until_parked();
    assert_eq!(
        shows.get(),
        2,
        "leaving the trigger must take the label away again"
    );
}

#[gpui::test]
fn a_click_cancels_the_pending_native_tooltip(cx: &mut TestAppContext) {
    use gpui::{
        AnyView, App, Context, InteractiveElement as _, IntoElement, Render,
        StatefulInteractiveElement as _, Styled as _, Window, div,
    };
    use std::time::Duration;

    struct Label;
    impl Render for Label {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().child("label")
        }
    }

    #[derive(Default)]
    struct Toggle {
        folded: bool,
        labels: Rc<RefCell<Vec<&'static str>>>,
    }
    impl Render for Toggle {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let label = if self.folded {
                "Unfold sidebar"
            } else {
                "Fold sidebar"
            };
            let labels = self.labels.clone();
            div()
                .id("fold")
                .w(px(200.))
                .h(px(40.))
                .tooltip(move |_, cx: &mut App| -> AnyView {
                    labels.borrow_mut().push(label);
                    cx.new(|_| Label).into()
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.folded = !this.folded;
                    cx.notify();
                }))
        }
    }

    let (toggle, context) = cx.add_window_view(|_, _| Toggle::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    let inside = point(px(20.), px(20.));
    let outside = point(px(20.), px(100.));
    let rest = |context: &mut VisualTestContext| {
        context.executor().advance_clock(Duration::from_secs(1));
        context.run_until_parked();
    };
    context.simulate_mouse_move(inside, None, Modifiers::default());
    context.simulate_click(inside, Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    context.simulate_mouse_move(point(px(25.), px(22.)), None, Modifiers::default());
    rest(context);
    context.update(|_, cx| {
        let toggle = toggle.read(cx);
        assert!(toggle.folded, "click should change the button state");
        assert!(
            toggle.labels.borrow().is_empty(),
            "click should cancel the old label"
        );
    });

    context.update(|window, cx| window.draw(cx).clear(cx));
    context.simulate_mouse_move(outside, None, Modifiers::default());
    context.simulate_mouse_move(inside, None, Modifiers::default());
    rest(context);
    context.update(|_, cx| {
        assert_eq!(
            toggle.read(cx).labels.borrow().as_slice(),
            &["Unfold sidebar"]
        )
    });
}

/// A tooltip that is not a string is refused where it was written.
///
/// Coercing it, or dropping it, would leave an element that looks tooltipped
/// and shows nothing when the pointer rests on it. The second half of the
/// message is the only place a script is told that the element form of a
/// tooltip is not bound yet — a function argument is caught one layer earlier,
/// by the same conversion that refuses one to `id`, and says only that.
#[gpui::test]
fn a_tooltip_that_is_not_a_string_is_refused_at_the_call_site(cx: &mut TestAppContext) {
    let message = render_error(
        cx,
        "label.js",
        r#"
import { div, View } from "gpui-kit";
import { Button } from "gpui-base";

export default class Toolbar extends View {
  render() {
    return Button.new("save").tooltip(42).child("Save");
  }
}
"#,
    );
    assert!(
        message.contains("tooltip(text) expects a string"),
        "the message has to name the method and the type it wanted: {message}"
    );
    assert!(
        message.contains("not bound yet"),
        "and has to say that the element form is the thing that is missing: {message}"
    );

    let message = render_error(
        cx,
        "label.js",
        r#"
import { div, View } from "gpui-kit";
import { Button } from "gpui-base";

export default class Toolbar extends View {
  render() {
    return Button.new("save").tooltip(() => "Save").child("Save");
  }
}
"#,
    );
    assert!(
        message.contains("`tooltip` does not take a function"),
        "a function is the mistake a script is most likely to make here: {message}"
    );
}
