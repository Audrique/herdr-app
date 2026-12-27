mod measured;
mod virtualized;

use crate::tests::render::RootedScriptView;
use crate::tests::window::{isolated_runtime, snapshot_text};
use crate::{ScriptView, ShellRuntime};
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};
use std::ops::Deref;
use std::rc::Rc;

/// Rebuilds the description so that what the item renderer recorded during the
/// last layout shows up in the tree.
///
/// A virtual list writes its state during GPUI's layout pass, which is *after*
/// the render that produced the description being laid out. Nothing about that
/// is a re-render, and it must not be — so the test asks for one.
pub(super) fn redraw_and_read(
    context: &mut VisualTestContext,
    view: &gpui::Entity<ScriptView>,
) -> String {
    context.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.invalidate();
            cx.notify();
        })
    });
    context.update(|window, cx| window.draw(cx).clear(cx));
    snapshot_text(context, view)
}

/// The `start..end` the item renderer was last asked for, read out of the tree.
pub(super) fn reported_range(tree: &str) -> (usize, usize) {
    let text = tree
        .split("range ")
        .nth(1)
        .unwrap_or_else(|| panic!("no reported range in: {tree}"));
    let (start, rest) = text.split_once("..").expect("a start and an end");
    let end = rest
        .split(|character: char| !character.is_ascii_digit())
        .next()
        .expect("an end");
    (
        start.parse().expect("a start index"),
        end.parse().expect("an end index"),
    )
}

pub(super) fn scroll_by(context: &mut VisualTestContext, dy: f32) {
    context.simulate_event(gpui::ScrollEvent {
        position: point(px(150.), px(100.)),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(dy))),
        ..Default::default()
    });
    context.update(|window, cx| window.draw(cx).clear(cx));
}

/// A 200px box of 20px rows shows about ten of them, and scrolling moves which
/// ten the script is asked for. Shared by the two lists that take a range.
pub(super) fn assert_the_visible_window_follows_the_scroll(cx: &mut TestAppContext, source: &str) {
    let (_runtime, _window, view, mut context) = mount_list_source(cx, source);

    let (start, end) = reported_range(&redraw_and_read(&mut context, &view));
    assert_eq!(start, 0, "an unscrolled list starts at its first item");
    assert!(
        (10..=13).contains(&end),
        "a 200px box of 20px rows shows about ten of five hundred, not {end}"
    );

    // Ten rows down. The script has to be asked again, with a different range:
    // that it is asked at all is the whole of what separates these components
    // from every other one, and that the range moves is what makes them lists
    // rather than a window onto the first screenful.
    scroll_by(&mut context, -200.);

    let (scrolled_start, scrolled_end) = reported_range(&redraw_and_read(&mut context, &view));
    assert_eq!(
        scrolled_start, 10,
        "200px of 20px rows is ten items; the window must start there"
    );
    assert!(
        scrolled_end > end,
        "the window must have moved down the collection: {scrolled_start}..{scrolled_end}"
    );
}

/// Rows are twenty pixels tall and the list starts at the top of the window, so
/// the third one covers 40..60 and its stable key is `2`.
pub(super) fn assert_a_click_reports_the_row_key(cx: &mut TestAppContext, source: &str, y: f32) {
    let (_runtime, _window, view, mut context) = mount_list_source(cx, source);

    context.simulate_click(point(px(150.), px(y)), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = redraw_and_read(&mut context, &view);
    assert!(
        tree.contains("clicked 2"),
        "the click must arrive with the item's stable key: {tree}"
    );
}

/// Loads one script source as the window's own root view and draws it once.
///
/// The view has to be the window's own root. A helper that drew it once into a
/// throwaway element would leave every later frame going to the real root
/// instead, and a lazy list only says anything once it has been laid out more
/// than once.
pub(super) fn mount_list_source(
    cx: &mut TestAppContext,
    source: &str,
) -> (
    Rc<ShellRuntime>,
    gpui::WindowHandle<RootedScriptView>,
    gpui::Entity<ScriptView>,
    VisualTestContext,
) {
    let runtime = isolated_runtime(cx);
    let view_type = runtime.load_source("rows.js", source).expect("load");

    let runtime_for_view = Rc::clone(&runtime);
    let window = cx.add_window(move |window, cx| {
        let view = runtime_for_view
            .instantiate_view(&view_type, window, cx)
            .expect("instantiate");
        RootedScriptView(view)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));
    let view = window
        .root(&mut context)
        .expect("view")
        .read_with(&context, |root, _| root.0.clone());
    (runtime, window, view, context)
}
