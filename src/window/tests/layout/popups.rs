use crate::window::tests::*;

#[gpui::test]
fn oversized_dialogs_popups_and_welcome_fit_inside_the_window(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "unused",
        "",
        json!({"id":"root", "type":"row", "children":[]}),
    );
    for kind in ["dialog", "popup", "window"] {
        view.update_in(cx, |this, window, cx| {
            this.open_overlay(
                kind.into(),
                json!({
                    "kind": kind, "mod": "frame-welcome", "width": 4000, "height": 4000,
                    "layout": {"id":"body", "type":"row", "children":[]}
                }),
                window,
                cx,
            );
        });
        // Movable frames measure on the first paint, center on the second.
        for _ in 0..2 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        view.update_in(cx, |this, window, cx| {
            let viewport = window.viewport_size();
            let b = this.bounds.borrow()[&format!("ov{kind}/body")];
            assert!(b.left() >= px(8.) && b.top() >= px(8.), "{kind}: {b:?}");
            assert!(
                b.right() <= viewport.width - px(6.) && b.bottom() <= viewport.height - px(6.),
                "{kind}: {b:?}"
            );
            assert!(
                b.size.width >= viewport.width - px(20.)
                    && b.size.height >= viewport.height - px(20.),
                "{kind}: {b:?}"
            );
            this.close_overlay(kind, window, cx);
        });
    }
}

#[gpui::test]
fn fitted_popups_use_their_rendered_size_at_the_window_edge(cx: &mut TestAppContext) {
    struct Popup {
        height: f32,
        edge: bool,
    }
    impl Render for Popup {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let viewport = window.viewport_size();
            let at = if self.edge {
                point(viewport.width - px(40.0), viewport.height - px(40.0))
            } else {
                point(px(100.0), px(200.0))
            };
            div()
                .size_full()
                .child(crate::window::render::overlays::position_popup(
                    at,
                    div()
                        .id("popup")
                        .debug_selector(|| "popup".into())
                        .w(px(220.0))
                        .max_h(viewport.height * 0.85)
                        .child(div().h(px(self.height))),
                ))
        }
    }
    let (view, cx) = cx.add_window_view(|_, _| Popup {
        height: 72.0,
        edge: false,
    });
    for (height, edge) in [(72.0, false), (72.0, true), (300.0, true)] {
        view.update(cx, |view, cx| {
            view.height = height;
            view.edge = edge;
            cx.notify();
        });
        cx.run_until_parked();
        let bounds = cx.debug_bounds("popup").unwrap();
        assert_eq!(bounds.size, size(px(220.0), px(height)));
        if edge {
            let viewport = cx.update(|window, _| window.viewport_size());
            assert_eq!(
                bounds.bottom_right(),
                point(viewport.width - px(8.0), viewport.height - px(8.0))
            );
        } else {
            assert_eq!(bounds.origin, point(px(100.0), px(200.0)));
        }
    }
}

#[test]
fn terminal_menu_is_a_root_layout_choice_that_roundtrips() {
    let mut root = crate::workspace::main_layout();
    assert_eq!(root.terminal_menu, None);
    assert!(
        serde_json::to_value(&root)
            .unwrap()
            .get("terminal_menu")
            .is_none()
    );
    root.terminal_menu = Some("personal-menu".into());
    let restored: crate::layout::Node =
        serde_json::from_value(serde_json::to_value(&root).unwrap()).unwrap();
    assert_eq!(restored.terminal_menu.as_deref(), Some("personal-menu"));
}

#[test]
fn toast_is_a_root_layout_choice_that_roundtrips() {
    let mut root = crate::workspace::main_layout();
    assert_eq!(root.toast, None);
    assert!(serde_json::to_value(&root).unwrap().get("toast").is_none());
    root.toast = Some("system-toast".into());
    let restored: crate::layout::Node =
        serde_json::from_value(serde_json::to_value(&root).unwrap()).unwrap();
    assert_eq!(restored.toast.as_deref(), Some("system-toast"));
}

#[test]
fn terminal_menu_preserves_clicked_target_and_uses_mod_dimensions() {
    use serde_json::json;
    let target = json!({ "pane": "p2", "terminal": "t8" });
    let stock = crate::window::views::overlays::terminal_menu_spec(
        "menu",
        &json!({}),
        "pane",
        target.clone(),
    );
    assert_eq!(stock["width"], 220.0);
    assert_eq!(stock["height"], 260.0);
    let custom = crate::window::views::overlays::terminal_menu_spec(
        "personal-menu",
        &json!({"kind": "dialog", "width": 310, "height": 120}),
        "pane",
        target.clone(),
    );
    assert_eq!(custom["mod"], "personal-menu");
    assert_eq!(custom["kind"], "popup");
    assert_eq!(custom["width"], 310.0);
    assert_eq!(custom["height"], 120.0);
    assert_eq!(custom["props"], json!({"tab": "pane", "target": target}));
    let partial = crate::window::views::overlays::terminal_menu_spec(
        "personal-menu",
        &json!({"width": 0.4}),
        "pane",
        json!({}),
    );
    assert_eq!(partial["width"], 0.4);
    assert_eq!(partial["height"], 260.0);
}

/// A popup opened near the right edge must snap back inside the window
/// with the 8 px margin: its body may not paint past the window border
/// (the reported right-edge menu clip).
#[gpui::test]
fn popup_at_right_edge_snaps_inside(cx: &mut TestAppContext) {
    struct PopupView {
        at: gpui::Point<gpui::Pixels>,
    }
    impl Render for PopupView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(crate::window::render::overlays::position_popup(
                    self.at,
                    div()
                        .id("popup-body")
                        .debug_selector(|| "POPUP".into())
                        .w(px(220.))
                        .h(px(140.))
                        .bg(gpui::rgb(0x00ff00)),
                ))
        }
    }
    let window = cx.open_window(size(px(800.), px(600.)), |_, _| PopupView {
        at: point(px(770.), px(100.)), // 220 wide: 770 + 220 = 990, well past the 800 px edge
    });
    cx.run_until_parked();
    let mut visual = gpui::VisualTestContext::from_window(window.into(), cx);
    let bounds = visual
        .debug_bounds("POPUP")
        .expect("the popup body never laid out");
    // The right edge sits exactly 8 px inside the window: SwitchAnchor alone
    // would turn the anchor around and stop 220 px short (right at 770), so
    // this range pins the margin, not just "somewhere inside". A pixel of
    // rounding is allowed.
    assert!(
        bounds.right() >= gpui::px(780.) && bounds.right() <= gpui::px(793.),
        "popup is not snapped to the right margin: right = {:?}",
        bounds.right(),
    );
    assert!(
        bounds.left() >= gpui::px(8.),
        "popup lost its left margin: left = {:?}",
        bounds.left(),
    );
}
