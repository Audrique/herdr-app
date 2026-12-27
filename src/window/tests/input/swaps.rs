#[test]
fn pane_swap_refuses_a_direction_that_is_not_a_string() {
    use serde_json::json;
    for direction in [
        json!(false),
        json!(1),
        json!(["left"]),
        json!({"to": "left"}),
    ] {
        for args in [
            json!({"direction": direction}),
            json!({"direction": direction, "target": "p2"}),
        ] {
            assert_eq!(
                crate::window::input::navigation::swap_by(&args),
                Err("pane.swap direction must be a string (or null to omit it)".into()),
                "{args}"
            );
        }
    }
    assert_eq!(
        crate::window::input::navigation::swap_by(&json!({"direction": null, "target": "p2"})),
        Ok(crate::window::SwapBy::Target("p2"))
    );
}

fn swap_model() -> crate::model::Model {
    use crate::layout::Axis;
    let mut m = crate::model::Model::default();
    m.add_space(
        "s1",
        "api",
        "/src",
        crate::model::Tab::new("c1", "", "x1", "t1"),
    );
    m.split("x1", Axis::Row, "x2", "t2");
    m.add_tab("s1", crate::model::Tab::new("c2", "", "x3", "t3"));
    m.select_tab("c1");
    m.focus_pane("x1");
    m
}

fn swap_state(m: &crate::model::Model) -> (Vec<String>, Vec<String>, Option<String>) {
    let order = |tab: &str| {
        m.tab(tab)
            .unwrap()
            .root
            .panes()
            .iter()
            .map(|n| n.id.clone())
            .collect()
    };
    (order("c1"), order("c2"), m.focused_pane())
}

#[test]
fn an_explicit_pane_swaps_with_its_neighbor_in_the_shown_tab() {
    let mut m = swap_model();
    assert_eq!(
        crate::window::input::navigation::swap_with_neighbor(&mut m, "x2", true, Some("x1".into())),
        Ok(())
    );
    assert_eq!(
        swap_state(&m),
        (
            vec!["x2".into(), "x1".into()],
            vec!["x3".into()],
            Some("x1".into())
        )
    );
    assert_eq!(
        crate::window::input::navigation::swap_with_neighbor(&mut m, "x2", true, None),
        Ok(())
    );
    assert_eq!(swap_state(&m).0, ["x2", "x1"]);
}

#[test]
fn an_explicit_pane_swap_by_direction_refuses_panes_it_cannot_place() {
    let mut m = swap_model();
    let container = m.tab("c1").unwrap().root.id.clone();
    let before = swap_state(&m);
    let cases = [
        ("nope".to_owned(), "no pane \"nope\"".to_owned()),
        (container.clone(), format!("no pane {container:?}")),
        (
            "x3".to_owned(),
            "pane.swap direction needs a pane in the shown tab, not \"x3\"".to_owned(),
        ),
    ];
    for (pane, error) in cases {
        assert_eq!(
            crate::window::input::navigation::swap_with_neighbor(
                &mut m,
                &pane,
                true,
                Some("x1".into())
            ),
            Err(error),
            "{pane}"
        );
        assert_eq!(swap_state(&m), before, "{pane}");
    }
}

#[test]
fn pane_swap_takes_exactly_one_of_direction_or_target() {
    use crate::window::SwapBy;
    use serde_json::json;
    for dir in ["left", "right", "up", "down"] {
        assert_eq!(
            crate::window::input::navigation::swap_by(&json!({"direction": dir})),
            Ok(SwapBy::Direction(dir))
        );
    }
    assert_eq!(
        crate::window::input::navigation::swap_by(&json!({"target": "p2", "pane": "p1"})),
        Ok(SwapBy::Target("p2"))
    );
    assert_eq!(
        crate::window::input::navigation::swap_by(&json!({"direction": "left", "target": "p2"})),
        Err("pane.swap takes direction or target, not both".into())
    );
    for neither in [
        json!({}),
        json!(null),
        json!({"pane": "p1"}),
        json!({"direction": null, "target": null}),
    ] {
        assert_eq!(
            crate::window::input::navigation::swap_by(&neither),
            Err("pane.swap needs direction or target".into()),
            "{neither}"
        );
    }
    assert_eq!(
        crate::window::input::navigation::swap_by(&json!({"direction": "sideways"})),
        Err("pane.swap direction is left, right, up or down, not \"sideways\"".into())
    );
}

#[test]
fn composition_commands_never_default_to_a_source_pane() {
    use serde_json::json;
    for name in [
        "pane.split",
        "pane.close",
        "pane.zoom",
        "pane.go",
        "pane.swap",
        "terminal.show",
    ] {
        assert!(
            crate::window::commands::needs_model_pane(name, &json!({})),
            "{name}"
        );
        assert!(
            crate::window::commands::needs_model_pane(name, &json!({"pane": null})),
            "{name}"
        );
    }
    for name in [
        "pane.split",
        "pane.close",
        "pane.zoom",
        "pane.swap",
        "terminal.show",
    ] {
        assert!(
            !crate::window::commands::needs_model_pane(name, &json!({"pane": "explicit-pane"})),
            "{name}"
        );
    }
    assert!(crate::window::commands::needs_model_pane(
        "pane.go",
        &json!({"pane": "explicit-pane"})
    ));
    for name in ["terminal.open", "terminal.keep"] {
        for place in ["right", "down"] {
            assert!(
                crate::window::commands::needs_model_pane(name, &json!({"place": place})),
                "{name} {place}"
            );
        }
        assert!(
            !crate::window::commands::needs_model_pane(name, &json!({})),
            "{name}"
        );
        assert!(
            !crate::window::commands::needs_model_pane(name, &json!({"place": "tab"})),
            "{name}"
        );
    }
    for name in [
        "pane.focus",
        "terminal.copy",
        "terminal.paste",
        "terminal.paste_image",
        "terminal.right_click",
    ] {
        assert!(
            !crate::window::commands::needs_model_pane(name, &json!({})),
            "{name}"
        );
    }
}
