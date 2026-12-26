use crate::window::tests::*;

#[gpui::test]
fn panes_resize_from_the_keyboard(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "unused",
        "",
        json!({
            "id": "root", "type": "block", "content": { "tab": "active" }
        }),
    );
    cx.simulate_resize(gpui::size(gpui::px(1000.0), gpui::px(600.0)));
    let mut split = crate::model::Tab::new("tb1", "", "p1", "t1");
    split.root.split(
        "p1",
        crate::window::Axis::Row,
        crate::model::pane("p2", "t2"),
        "row".into(),
    );
    view.update_in(cx, |this, window, cx| {
        this.model.add_space("sp1", "", "/tmp", split);
        this.documents.entry(String::new()).or_default().available = true;
        this.sync_views(window, cx);
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let sizes = |this: &crate::window::AppWindow| {
        serde_json::to_value(&this.model.tab("tb1").unwrap().root).unwrap()
    };
    view.update_in(cx, |this, window, cx| {
        let before = sizes(this);
        let r = this.run_as(
            "pane.resize",
            json!({ "pane": "p1", "direction": "sideways" }),
            false,
            window,
            cx,
        );
        assert!(r.get("error").is_some(), "{r}");
        assert!(
            this.run_as(
                "pane.resize",
                json!({ "pane": "nope", "direction": "left" }),
                false,
                window,
                cx
            )
            .get("error")
            .is_some()
        );
        this.documents.get_mut("").unwrap().available = false;
        let r = this.run_as(
            "pane.resize",
            json!({ "pane": "p1", "direction": "right" }),
            false,
            window,
            cx,
        );
        assert!(
            r.get("error").is_some(),
            "its machine's layout is unavailable: {r}"
        );
        assert_eq!(sizes(this), before);
        this.documents.get_mut("").unwrap().available = true;
        let r = this.run_as(
            "pane.resize",
            json!({ "pane": "p1", "direction": "right" }),
            false,
            window,
            cx,
        );
        assert!(r.get("error").is_none(), "{r}");
        assert_ne!(sizes(this), before, "the divider moved");
        this.model.tab_mut("tb1").unwrap().root.split(
            "p1",
            crate::window::Axis::Column,
            crate::model::pane("p3", "t3"),
            "col".into(),
        );
        this.sync_views(window, cx);
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let hide = |this: &mut crate::window::AppWindow, hidden: bool| {
        this.model
            .tab_mut("tb1")
            .unwrap()
            .root
            .find_mut("col")
            .unwrap()
            .hidden = hidden
    };
    view.update_in(cx, |this, window, cx| {
        hide(this, true);
        let before = sizes(this);
        let r = this.run_as(
            "pane.resize",
            json!({ "pane": "p1", "direction": "down" }),
            false,
            window,
            cx,
        );
        assert!(
            r.get("error").is_some(),
            "drawn before, but in a hidden branch now: {r}"
        );
        assert_eq!(sizes(this), before);
        hide(this, false);
        let stack = this
            .model
            .tab_mut("tb1")
            .unwrap()
            .root
            .find_mut("col")
            .unwrap();
        stack.kind = crate::window::Kind::Stack {
            children: stack.children().to_vec(),
            active: Some("p3".into()),
            header: None,
        };
        let before = sizes(this);
        for pane in ["p1", "col"] {
            let r = this.run_as(
                "pane.resize",
                json!({ "pane": pane, "direction": "right" }),
                false,
                window,
                cx,
            );
            assert!(
                r.get("error").is_some(),
                "the inactive pane and its container cannot resize the visible row: {r}"
            );
            assert_eq!(sizes(this), before);
        }
        this.model
            .add_tab("sp1", crate::model::Tab::new("tb2", "", "q1", "u1"));
        this.sync_views(window, cx);
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    view.update_in(cx, |this, window, cx| {
        let before = sizes(this);
        let r = this.run_as(
            "pane.resize",
            json!({ "pane": "p1", "direction": "left" }),
            false,
            window,
            cx,
        );
        assert!(
            r.get("error").is_some(),
            "drawn before, but not on screen now: {r}"
        );
        assert_eq!(sizes(this), before);
        let r = this.run_as(
            "pane.resize",
            json!({ "direction": "left" }),
            false,
            window,
            cx,
        );
        assert!(
            r.get("error").is_none(),
            "the focused pane, with nothing beside it: nothing to move, {r}"
        );
    });
}

#[gpui::test]
fn panes_take_names(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "unused",
        "",
        json!({
            "id": "root", "type": "block", "content": { "tab": "active" }
        }),
    );
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.model.add_space(
                "sp1",
                "",
                "/tmp",
                crate::model::Tab::new("tb1", "", "p1", "t1"),
            );
            this.documents.entry(String::new()).or_default().available = true;
            this.sync_views(window, cx);
            let title = |this: &crate::window::AppWindow| {
                this.model
                    .tab("tb1")
                    .and_then(|c| c.root.find("p1"))
                    .and_then(|n| n.title.clone())
            };
            let r = this.run_as(
                "pane.rename",
                json!({ "pane": "p1", "name": "  server  " }),
                false,
                window,
                cx,
            );
            assert!(r.get("error").is_none(), "{r}");
            assert_eq!(title(this).as_deref(), Some("server"), "trimmed");
            assert!(
                this.run_as("pane.rename", json!({ "name": "" }), false, window, cx)
                    .get("error")
                    .is_none()
            );
            assert_eq!(
                title(this),
                None,
                "empty: unnamed again (default: the focused pane)"
            );
            assert!(
                this.run_as(
                    "pane.rename",
                    json!({ "pane": "nope", "name": "x" }),
                    false,
                    window,
                    cx
                )
                .get("error")
                .is_some()
            );
            assert!(
                this.run_as("pane.rename", json!({ "pane": "p1" }), false, window, cx)
                    .get("error")
                    .is_some(),
                "scripts get no prompt"
            );
            let rows = this.history.rows(|_| true);
            assert_eq!(
                rows.as_array().unwrap().len(),
                2,
                "failed commands are not actions"
            );
            let undo = json!({"entry": rows[0]["id"]});
            assert!(
                this.run_as("app.undo", undo.clone(), false, window, cx)
                    .get("error")
                    .is_some()
            );
            this.run("app.undo", undo.clone(), window, cx);
            assert_eq!(title(this).as_deref(), Some("server"));
            assert!(
                this.run_as("app.undo", undo, true, window, cx)
                    .get("error")
                    .is_some()
            );
            this.run("pane.rename", json!({}), window, cx);
            assert_eq!(
                this.overlays.iter().filter(|o| o.id == "rename").count(),
                1,
                "a person is asked"
            );
        })
    });
}
