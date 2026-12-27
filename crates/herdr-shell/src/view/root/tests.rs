use super::*;
use gpui::FocusHandle;
use gpui::{TestAppContext, VisualTestContext};
use gpui_base::Placement;

use crate::tests::window::{BlankWindow, shell_root};

fn view(cx: &mut VisualTestContext) -> AnyView {
    cx.update(|_, cx| cx.new(|_| BlankWindow).into())
}

struct Field {
    handle: FocusHandle,
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // A focusable box in the top-left corner; everything else in the
        // window is background that wants nothing.
        div().size_full().child(
            div()
                .id("field")
                .track_focus(&self.handle)
                .w(px(100.))
                .h(px(50.)),
        )
    }
}

fn shell_root_with_field(cx: &mut TestAppContext) -> (FocusHandle, &mut VisualTestContext) {
    cx.update(crate::init);
    let handle = std::rc::Rc::new(std::cell::RefCell::new(None));
    let (_, cx) = cx.add_window_view({
        let handle = handle.clone();
        move |window, cx| {
            let content = cx
                .new(|cx| {
                    let focus = cx.focus_handle();
                    *handle.borrow_mut() = Some(focus.clone());
                    Field { handle: focus }
                })
                .into();
            ShellRoot::new(content, window, cx)
        }
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let handle = handle.borrow().clone().expect("field focus handle");
    (handle, cx)
}

#[gpui::test]
fn a_press_on_the_background_clears_the_keyboard(cx: &mut TestAppContext) {
    let (field, cx) = shell_root_with_field(cx);

    cx.update(|window, cx| window.focus(&field, cx));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(cx.update(|window, _| field.is_focused(window)));

    // Well clear of the field, on nothing that tracks focus.
    cx.simulate_click(gpui::point(px(400.), px(400.)), gpui::Modifiers::default());

    assert!(
        !cx.update(|window, _| field.is_focused(window)),
        "a press on the background must not leave a caret blinking in a field the pointer has left"
    );
}

#[gpui::test]
fn a_press_on_a_focusable_element_does_not_clear_it(cx: &mut TestAppContext) {
    let (field, cx) = shell_root_with_field(cx);

    // Pressing the field focuses it, and pressing it again while it is
    // already focused must not blur and refocus it: that churn is what
    // would interrupt an IME composition and fire a spurious blur.
    cx.simulate_click(gpui::point(px(10.), px(10.)), gpui::Modifiers::default());
    assert!(cx.update(|window, _| field.is_focused(window)));

    cx.simulate_click(gpui::point(px(20.), px(20.)), gpui::Modifiers::default());
    assert!(
        cx.update(|window, _| field.is_focused(window)),
        "the root must leave focus alone when the press landed on something that took it"
    );
}

#[gpui::test]
fn closing_the_top_dialog_leaves_the_one_below(cx: &mut TestAppContext) {
    let (root, cx) = shell_root(cx);
    let (first, second) = (view(cx), view(cx));

    root.update_in(cx, |root, window, cx| {
        root.open_dialog(first.clone(), window, cx)
    });
    root.update_in(cx, |root, window, cx| {
        root.open_dialog(second.clone(), window, cx)
    });
    assert_eq!(root.read_with(cx, |root, _| root.dialog_count()), 2);

    assert!(root.update_in(cx, |root, window, cx| root.close_dialog(window, cx)));
    assert_eq!(root.read_with(cx, |root, _| root.dialog_count()), 1);
    assert_eq!(
        root.read_with(cx, |root, _| root.topmost_dialog().map(|v| v.entity_id())),
        Some(first.entity_id())
    );

    // The stack empties one dialog per close, and reports when it is done.
    assert!(root.update_in(cx, |root, window, cx| root.close_dialog(window, cx)));
    assert!(!root.update_in(cx, |root, window, cx| root.close_dialog(window, cx)));
}

#[gpui::test]
fn escape_closes_only_the_topmost_dialog(cx: &mut TestAppContext) {
    let (root, cx) = shell_root(cx);
    let (first, second) = (view(cx), view(cx));

    root.update_in(cx, |root, window, cx| {
        root.open_dialog(first.clone(), window, cx)
    });
    root.update_in(cx, |root, window, cx| root.open_dialog(second, window, cx));
    cx.update(|window, cx| window.draw(cx).clear(cx));

    cx.simulate_keystrokes("escape");
    assert_eq!(root.read_with(cx, |root, _| root.dialog_count()), 1);
    assert_eq!(
        root.read_with(cx, |root, _| root.topmost_dialog().map(|v| v.entity_id())),
        Some(first.entity_id())
    );
}

#[gpui::test]
fn a_dialog_that_refuses_escape_stays_open(cx: &mut TestAppContext) {
    let (root, cx) = shell_root(cx);
    let content = view(cx);

    root.update_in(cx, |root, window, cx| {
        root.open_dialog_with(
            content,
            DialogOptions::default().escape_dismissable(false),
            window,
            cx,
        )
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));

    cx.simulate_keystrokes("escape");
    assert_eq!(root.read_with(cx, |root, _| root.dialog_count()), 1);
}

#[gpui::test]
fn closing_a_dialog_restores_the_previous_focus(cx: &mut TestAppContext) {
    let (root, cx) = shell_root(cx);
    let content = view(cx);

    let before = cx.update(|window, cx| {
        let handle = cx.focus_handle();
        handle.focus(window, cx);
        handle
    });

    root.update_in(cx, |root, window, cx| root.open_dialog(content, window, cx));
    assert_ne!(
        cx.update(|window, cx| window.focused(cx)),
        Some(before.clone())
    );

    root.update_in(cx, |root, window, cx| root.close_dialog(window, cx));
    assert_eq!(cx.update(|window, cx| window.focused(cx)), Some(before));
}

#[gpui::test]
fn a_nested_dialog_restores_focus_to_the_one_below(cx: &mut TestAppContext) {
    let (root, cx) = shell_root(cx);
    let (first, second) = (view(cx), view(cx));

    root.update_in(cx, |root, window, cx| root.open_dialog(first, window, cx));
    let outer_focus = cx.update(|window, cx| window.focused(cx));

    root.update_in(cx, |root, window, cx| root.open_dialog(second, window, cx));
    root.update_in(cx, |root, window, cx| root.close_dialog(window, cx));

    assert_eq!(cx.update(|window, cx| window.focused(cx)), outer_focus);
}

#[gpui::test]
fn closing_all_dialogs_restores_the_focus_the_stack_started_from(cx: &mut TestAppContext) {
    let (root, cx) = shell_root(cx);
    let (first, second) = (view(cx), view(cx));

    let before = cx.update(|window, cx| {
        let handle = cx.focus_handle();
        handle.focus(window, cx);
        handle
    });

    root.update_in(cx, |root, window, cx| root.open_dialog(first, window, cx));
    root.update_in(cx, |root, window, cx| root.open_dialog(second, window, cx));
    root.update_in(cx, |root, window, cx| root.close_all_dialogs(window, cx));

    assert_eq!(root.read_with(cx, |root, _| root.dialog_count()), 0);
    assert_eq!(cx.update(|window, cx| window.focused(cx)), Some(before));
}

#[gpui::test]
fn a_sheet_is_replaced_rather_than_stacked(cx: &mut TestAppContext) {
    let (root, cx) = shell_root(cx);
    let (first, second) = (view(cx), view(cx));

    let before = cx.update(|window, cx| {
        let handle = cx.focus_handle();
        handle.focus(window, cx);
        handle
    });

    root.update_in(cx, |root, window, cx| {
        root.open_sheet(Placement::Right, first, window, cx)
    });
    root.update_in(cx, |root, window, cx| {
        root.open_sheet(Placement::Left, second.clone(), window, cx)
    });
    assert_eq!(
        root.read_with(cx, |root, _| root.sheet().map(|v| v.entity_id())),
        Some(second.entity_id())
    );

    // The replacement inherited the first sheet's restore target, so one
    // close returns to the window rather than to the sheet it replaced.
    assert!(root.update_in(cx, |root, window, cx| root.close_sheet(window, cx)));
    assert_eq!(cx.update(|window, cx| window.focused(cx)), Some(before));
    assert!(!root.update_in(cx, |root, window, cx| root.close_sheet(window, cx)));
}

#[gpui::test]
fn changing_a_sheet_behind_dialogs_preserves_the_focus_chain(cx: &mut TestAppContext) {
    let (root, cx) = shell_root(cx);
    let before = cx.update(|window, cx| {
        let handle = cx.focus_handle();
        handle.focus(window, cx);
        handle
    });
    let (first, second) = (view(cx), view(cx));
    root.update_in(cx, |root, window, cx| root.open_dialog(first, window, cx));
    let outer = cx.update(|window, cx| window.focused(cx));
    root.update_in(cx, |root, window, cx| root.open_dialog(second, window, cx));
    let top = cx.update(|window, cx| window.focused(cx));
    for edge in [Placement::Right, Placement::Left] {
        let sheet = view(cx);
        root.update_in(cx, |root, window, cx| {
            root.open_sheet(edge, sheet, window, cx)
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(cx.update(|window, cx| window.focused(cx)), top);
    }
    cx.simulate_keystrokes("escape");
    assert_eq!(cx.update(|window, cx| window.focused(cx)), outer);
    root.update_in(cx, |root, window, cx| root.close_all_dialogs(window, cx));
    let sheet = cx.update(|window, cx| window.focused(cx));
    assert!(sheet.is_some() && sheet != outer && sheet != top && sheet != Some(before.clone()));

    let last = view(cx);
    root.update_in(cx, |root, window, cx| root.open_dialog(last, window, cx));
    let last = cx.update(|window, cx| window.focused(cx));
    root.update_in(cx, |root, window, cx| root.close_sheet(window, cx));
    assert_eq!(cx.update(|window, cx| window.focused(cx)), last);
    root.update_in(cx, |root, window, cx| root.close_dialog(window, cx));
    assert_eq!(cx.update(|window, cx| window.focused(cx)), Some(before));
}

#[gpui::test]
fn every_layer_draws_together(cx: &mut TestAppContext) {
    let (root, cx) = shell_root(cx);
    let (sheet, first, second) = (view(cx), view(cx), view(cx));

    root.update_in(cx, |root, window, cx| {
        root.open_sheet(Placement::Right, sheet, window, cx);
        root.open_dialog(first, window, cx);
        root.open_dialog(second, window, cx);
        root.push_toast(ToastRequest::new("Saved"), window, cx);
    });

    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(root.read_with(cx, |root, _| root.dialog_count()), 2);
    assert!(root.read_with(cx, |root, _| root.sheet().is_some()));
    assert_eq!(root.read_with(cx, |root, _| root.toast_count()), 1);
}

#[gpui::test]
fn a_dismissed_toast_is_unmounted_once_its_exit_completes(cx: &mut TestAppContext) {
    let (root, cx) = shell_root(cx);

    root.update_in(cx, |root, window, cx| {
        root.push_toast(ToastRequest::new("Saved").with_id("saved"), window, cx)
    });
    assert_eq!(root.read_with(cx, |root, _| root.toast_count()), 1);

    assert!(root.update(cx, |root, cx| root.remove_toast("saved", cx)));
    // Still mounted: dismissal starts the exit transition.
    assert_eq!(root.read_with(cx, |root, _| root.toast_count()), 1);

    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(root.read_with(cx, |root, _| root.toast_count()), 0);
}

#[gpui::test]
fn timeout_applies_to_foreground_and_background_windows(cx: &mut TestAppContext) {
    for active in [false, true] {
        let (root, cx) = shell_root(cx);
        if active {
            cx.update(|window, _| window.activate_window());
            cx.run_until_parked();
        }
        root.update_in(cx, |root, window, cx| {
            assert_eq!(window.is_window_active(), active);
            root.push_toast(
                ToastRequest::new("Saved").with_timeout(Some(Duration::from_secs(1))),
                window,
                cx,
            );
        });
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        assert_eq!(root.read_with(cx, |root, _| root.toast_count()), 0);
    }
}

#[gpui::test]
fn pushing_the_same_toast_id_replaces_it(cx: &mut TestAppContext) {
    let (root, cx) = shell_root(cx);

    for _ in 0..3 {
        root.update_in(cx, |root, window, cx| {
            root.push_toast(ToastRequest::new("Saved").with_id("saved"), window, cx)
        });
    }
    assert_eq!(root.read_with(cx, |root, _| root.toast_count()), 1);
}

#[gpui::test]
fn toasts_pushed_without_an_id_stack(cx: &mut TestAppContext) {
    let (root, cx) = shell_root(cx);

    for _ in 0..3 {
        root.update_in(cx, |root, window, cx| {
            root.push_toast(ToastRequest::new("Saved"), window, cx)
        });
    }
    assert_eq!(root.read_with(cx, |root, _| root.toast_count()), 3);
}
