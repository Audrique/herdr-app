use crate::window::tests::*;

#[test]
fn going_back_into_a_split_column_takes_its_top_pane_whatever_the_fractions() {
    let r =
        |x: f32, y: f32, w: f32, h: f32| gpui::Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    // An odd height splits into halves a fraction apart, the bottom one larger.
    let column = || {
        vec![
            ("top".to_owned(), r(0.0, 0.0, 400.0, 300.4)),
            ("bottom".to_owned(), r(0.0, 300.4, 400.0, 300.6)),
        ]
    };
    assert_eq!(
        crate::window::input::navigation::nearest(
            r(401.0, 0.0, 399.0, 601.0),
            "left",
            column(),
            &[]
        )
        .as_deref(),
        Some("top")
    );
    // More overlap by a pixel or more still decides.
    assert_eq!(
        crate::window::input::navigation::nearest(
            r(401.0, 250.0, 399.0, 351.0),
            "left",
            column(),
            &[]
        )
        .as_deref(),
        Some("bottom")
    );
    // A visited pane wins even when an unvisited pane has more overlap.
    assert_eq!(
        crate::window::input::navigation::nearest(
            r(401.0, 250.0, 399.0, 351.0),
            "left",
            column(),
            &["top".to_owned()]
        )
        .as_deref(),
        Some("top")
    );
}

#[test]
fn directional_round_trips_return_to_the_recent_pane_in_either_split() {
    let r =
        |x: f32, y: f32, w: f32, h: f32| gpui::Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    for (a, b, other, out, back) in [
        (
            r(0.0, 0.0, 400.0, 300.4),
            r(0.0, 300.4, 400.0, 300.6),
            r(401.0, 0.0, 399.0, 601.0),
            "right",
            "left",
        ),
        (
            r(0.0, 0.0, 300.4, 400.0),
            r(300.4, 0.0, 300.6, 400.0),
            r(0.0, 401.0, 601.0, 399.0),
            "down",
            "up",
        ),
    ] {
        let split = || vec![("a".to_owned(), a), ("b".to_owned(), b)];
        assert_eq!(
            crate::window::input::navigation::nearest(other, back, split(), &[]).as_deref(),
            Some("a")
        );
        let mut history = Vec::new();
        for (id, bounds) in [("a", a), ("b", b), ("a", a)] {
            crate::window::input::remember_pane(&mut history, id);
            assert_eq!(
                crate::window::input::navigation::nearest(
                    bounds,
                    out,
                    vec![("other".to_owned(), other)],
                    &history
                )
                .as_deref(),
                Some("other")
            );
            crate::window::input::remember_pane(&mut history, "other");
            assert_eq!(
                crate::window::input::navigation::nearest(other, back, split(), &history)
                    .as_deref(),
                Some(id)
            );
            crate::window::input::remember_pane(&mut history, id);
        }
        assert_eq!(history.len(), 3);
        // Recency cannot select a pane outside the requested direction.
        assert_eq!(
            crate::window::input::navigation::nearest(other, out, split(), &history),
            None
        );
    }
}

#[gpui::test]
fn tab_move_by_steps_the_active_tab(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "unused",
        "",
        json!({
            "id": "context", "type": "block", "content": { "tab": "active" }
        }),
    );
    let order = |this: &crate::window::AppWindow| {
        this.model
            .active_space()
            .unwrap()
            .tabs
            .iter()
            .map(|c| c.id.clone())
            .collect::<Vec<_>>()
    };
    view.update_in(cx, |this, window, cx| {
        this.model.add_space(
            "space",
            "test",
            "/",
            crate::model::Tab::new("t1", "", "a", "term-a"),
        );
        this.model
            .add_tab_unselected("space", crate::model::Tab::new("t2", "", "b", "term-b"));
        this.model
            .add_tab_unselected("space", crate::model::Tab::new("t3", "", "c", "term-c"));
        this.documents.entry(String::new()).or_default().available = true;
        this.sync_views(window, cx);
        for (by, expected) in [
            (1, ["t2", "t1", "t3"]),
            (1, ["t2", "t3", "t1"]),
            (1, ["t1", "t2", "t3"]),
            (-1, ["t2", "t3", "t1"]),
        ] {
            let out = this.run_as("tab.move", json!({ "by": by }), false, window, cx);
            assert!(out.get("error").is_none(), "{out}");
            assert_eq!(order(this), expected, "by {by}");
            assert_eq!(this.model.active_tab().unwrap().id, "t1");
        }
        let out = this.run_as("tab.move", json!({ "index": 1 }), false, window, cx);
        assert!(out.get("error").is_none(), "{out}");
        assert_eq!(order(this), ["t1", "t2", "t3"]);
        for args in [json!({}), json!({ "index": 1, "by": 1 })] {
            let out = this.run_as("tab.move", args.clone(), false, window, cx);
            assert!(out.get("error").is_some(), "{args}: {out}");
            assert_eq!(order(this), ["t1", "t2", "t3"]);
        }
    });
}

#[gpui::test]
fn directional_navigation_moves_zoom_and_keyboard_focus(cx: &mut gpui::TestAppContext) {
    use crate::model::pane;
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "unused",
        "",
        json!({
            "id": "context", "type": "block", "content": { "tab": "active" }
        }),
    );
    let mut tab = crate::model::Tab::new("tab", "", "a", "term-a");
    tab.root.split(
        "a",
        crate::layout::Axis::Row,
        pane("b", "term-b"),
        "row".into(),
    );
    tab.root.split(
        "b",
        crate::layout::Axis::Column,
        pane("c", "term-c"),
        "column".into(),
    );
    tab.focus("c");
    tab.zoomed = Some("c".into());
    view.update_in(cx, |this, window, cx| {
        this.model.add_space("space", "test", "/", tab);
        this.sync_views(window, cx);
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    view.update(cx, |this, _| {
        assert!(
            !this.bounds.borrow().contains_key("a"),
            "start without cached split bounds"
        );
        assert!(!this.bounds.borrow().contains_key("b"));
    });
    for (direction, expected) in [
        ("up", "b"),
        ("down", "c"),
        ("left", "a"),
        ("right", "c"),
        ("right", "c"),
    ] {
        view.update_in(cx, |this, window, cx| {
            this.run("pane.go", json!({"direction": direction}), window, cx)
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        view.update_in(cx, |this, window, _| {
            let tab = this.model.active_tab().unwrap();
            assert_eq!(tab.zoomed.as_deref(), Some(expected), "{direction}");
            assert_eq!(tab.focused.as_deref(), Some(expected));
            assert_eq!(tab.shown().id, expected);
            assert!(this.terms[expected].focus.is_focused(window));
        });
    }
    // A user can opt into direct pane navigation on any platform.
    cx.update(|_, app| {
        let keys = r#"{"global":{"alt-h":"pane.go:left","alt-l":"pane.go:right"}}"#;
        app.bind_keys(crate::keys::parse(keys, app).unwrap());
    });
    let (left, right) = ("alt-h", "alt-l");
    cx.simulate_keystrokes(left);
    cx.update(|window, cx| window.draw(cx).clear(cx));
    view.update_in(cx, |this, window, cx| {
        assert_eq!(
            this.model.active_tab().unwrap().zoomed.as_deref(),
            Some("a")
        );
        assert!(this.terms["a"].focus.is_focused(window));
        this.run("pane.zoom", json!({}), window, cx);
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.simulate_keystrokes(right);
    cx.update(|window, cx| window.draw(cx).clear(cx));
    view.update_in(cx, |this, window, _| {
        let tab = this.model.active_tab().unwrap();
        assert_eq!(tab.zoomed, None);
        assert_eq!(tab.focused.as_deref(), Some("c"));
        assert!(this.terms["c"].focus.is_focused(window));
    });
}
