use crate::window::tests::*;

#[gpui::test]
fn conflicting_pane_style_suppresses_sheet_corners(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let mut layout = json!({
        "id": "sheet",
        "type": "row",
        "titlebar": "none",
        "background": "#101010",
        "corners": {"radii": [11, 11, 11, 11], "outside": "#d8295f"},
        "children": [{
            "id": "tabs",
            "type": "block",
            "content": {
                "tab": "active",
                "pane": {
                    "lone": false,
                    "focus_lone": false,
                    "focus": {"width": 1, "color": "#00ff0080"}
                }
            }
        }]
    });
    let (view, cx) = open_window(cx, "unused", "", layout.clone());
    let cover_painted = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.painted_quads().iter().any(|quad| {
                quad.border_color == crate::workspace::settings::color_or_literal("#d8295f")
            })
        })
    };
    assert!(!cover_painted(cx), "no space");

    view.update_in(cx, |this, window, cx| {
        this.model.add_space(
            "space",
            "test",
            "/",
            crate::model::Tab::new("tab", "", "a", "term-a"),
        );
        this.sync_views(window, cx);
    });
    assert!(!cover_painted(cx), "one pane");

    view.update_in(cx, |this, window, cx| {
        let tab = this.model.tab_mut("tab").unwrap();
        tab.root.split(
            "a",
            crate::layout::Axis::Row,
            crate::model::pane("b", "term-b"),
            "row".into(),
        );
        tab.zoomed = Some("a".into());
        this.sync_views(window, cx);
    });
    assert!(!cover_painted(cx), "zoomed split");

    layout["children"][0]["content"]["pane"]["focus"]["color"] = json!("#00ff00");
    view.update_in(cx, |this, window, cx| {
        this.run("layout.set", json!({"layout": layout}), window, cx)
    });
    assert!(cover_painted(cx), "an opaque focus line allows the cover");
}

#[gpui::test]
fn pane_corners_follow_the_tab_style(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }

    let desk = "#101010";
    let outside = "#d8295f";
    let border = "#3a7bd5";
    let block = json!({
        "id": "tabs",
        "type": "block",
        "titlebar": "none",
        "background": desk,
        "content": {
            "tab": "active",
            "pane": {
                "lone": false,
                "focus_lone": false,
                "border": { "width": 2, "color": border },
                "corners": { "radii": [11, 11, 11, 11], "outside": desk }
            }
        }
    });
    let (view, cx) = open_window(cx, "unused", "", block.clone());
    let painted = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.painted_quads()
        })
    };
    let corner_masks = |quads: &[gpui::Quad], color, rounded| {
        let mut groups: Vec<(
            gpui::Bounds<gpui::ScaledPixels>,
            gpui::Bounds<gpui::ScaledPixels>,
        )> = Vec::new();
        for quad in quads {
            if quad.border_color != color || (rounded && quad.corner_radii == Default::default()) {
                continue;
            }
            if let Some((_, mask)) = groups.iter_mut().find(|(bounds, _)| *bounds == quad.bounds) {
                *mask = mask.union(&quad.content_mask.bounds);
            } else {
                groups.push((quad.bounds, quad.content_mask.bounds));
            }
        }
        let mut masks = groups.into_iter().map(|(_, mask)| mask).collect::<Vec<_>>();
        masks.sort_by(|a, b| {
            a.origin
                .y
                .0
                .total_cmp(&b.origin.y.0)
                .then_with(|| a.origin.x.0.total_cmp(&b.origin.x.0))
        });
        masks
    };
    let covers = |cx: &mut gpui::VisualTestContext, color| {
        corner_masks(
            &painted(cx),
            crate::workspace::settings::color_or_literal(color),
            false,
        )
    };
    let corners_with_border_arcs = |cx: &mut gpui::VisualTestContext| {
        let quads = painted(cx);
        let arcs = corner_masks(
            &quads,
            crate::workspace::settings::color_or_literal(border),
            true,
        );
        corner_masks(
            &quads,
            crate::workspace::settings::color_or_literal(desk),
            false,
        )
        .iter()
        .filter(|cover| arcs.iter().any(|line| cover.intersect(line) == *line))
        .count()
    };
    assert!(covers(cx, desk).is_empty(), "no tab");

    view.update_in(cx, |this, window, cx| {
        let one = crate::model::Tab::new("one", "", "a", "term-a");
        let mut split = crate::model::Tab::new("split", "", "b", "term-b");
        split.root.split(
            "b",
            crate::layout::Axis::Row,
            crate::model::pane("c", "term-c"),
            "row".into(),
        );
        let mut empty = crate::model::Tab::new("empty", "", "unused", "unused");
        empty.root =
            crate::layout::Node::new("empty-row", crate::layout::Kind::Row { children: vec![] });
        empty.focused = None;
        this.model.add_space("space", "test", "/", one);
        this.model.add_tab_unselected("space", split);
        this.model.add_tab_unselected("space", empty);
        this.sync_views(window, cx);
    });
    let single = covers(cx, desk);
    assert!(!single.is_empty(), "the lone pane rounds without its frame");
    assert!(
        covers(cx, border).is_empty(),
        "the unframed pane has no border"
    );

    let mut framed = block.clone();
    framed["content"]["pane"]["lone"] = json!(true);
    for (layout, expected) in [(framed, 4), (block.clone(), 0)] {
        view.update_in(cx, |this, window, cx| {
            this.run("layout.set", json!({ "layout": layout }), window, cx);
        });
        assert_eq!(
            corners_with_border_arcs(cx),
            expected,
            "border arcs on the lone pane"
        );
    }

    let select = |cx: &mut gpui::VisualTestContext, id| {
        view.update_in(cx, |this, window, cx| {
            assert!(this.model.select_tab(id));
            this.sync_views(window, cx);
        });
    };
    select(cx, "split");
    assert_eq!(
        covers(cx, desk).len(),
        single.len() * 2,
        "both split panes round"
    );
    assert_eq!(
        corners_with_border_arcs(cx),
        8,
        "both pane borders follow all four corners"
    );
    view.update_in(cx, |this, window, cx| {
        this.model.tab_mut("split").unwrap().zoomed = Some("b".into());
        this.sync_views(window, cx);
    });
    assert_eq!(
        covers(cx, desk),
        single,
        "the zoomed pane occupies the same corners"
    );
    assert_eq!(
        corners_with_border_arcs(cx),
        4,
        "the zoomed pane keeps its border arcs"
    );
    select(cx, "one");
    assert_eq!(
        covers(cx, desk),
        single,
        "returning to the lone pane keeps its shape"
    );
    select(cx, "empty");
    assert!(covers(cx, desk).is_empty(), "an empty tab has no pane cut");

    view.update_in(cx, |this, window, cx| {
        let tab = this.model.tab_mut("split").unwrap();
        tab.root.find_mut("c").unwrap().background =
            Some(crate::layout::Background::Color("#222222".into()));
        this.sync_views(window, cx);
    });
    select(cx, "split");
    assert!(
        covers(cx, desk).is_empty(),
        "zoom cannot hide a conflicting backdrop"
    );

    select(cx, "one");
    let layout = json!({
        "id": "outer",
        "type": "row",
        "titlebar": "none",
        "corners": { "radii": [11, 11, 11, 11], "outside": outside },
        "children": [block]
    });
    view.update_in(cx, |this, window, cx| {
        this.run("layout.set", json!({ "layout": layout }), window, cx);
    });
    assert!(
        !covers(cx, outside).is_empty(),
        "the container cover is painted"
    );
    assert!(
        covers(cx, desk).is_empty(),
        "the pane does not add a second cover"
    );
}
