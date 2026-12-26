#[test]
fn automatic_adoption_matches_across_screens_and_machine_names() {
    use crate::{mirror::Document, model::Model};
    for tab in [None, Some("tab")] {
        let mut local = Model::default();
        let mut remote = Model::default();
        let local_results =
            ["t1", "t2"].map(|addr| (addr.into(), "space".into(), tab.map(str::to_owned)));
        let remote_results = ["server/t2", "server/t1"].map(|addr| {
            (
                addr.into(),
                "server/space".into(),
                tab.map(|_| "server/tab".into()),
            )
        });
        crate::window::session::adoption::adopt_layouts(&mut local, local_results.into(), |_| {
            "/work".into()
        });
        crate::window::session::adoption::adopt_layouts(&mut remote, remote_results.into(), |_| {
            "/work".into()
        });
        let expected = Document::capture(&local, None);
        assert_eq!(expected, Document::capture(&remote, Some("server")));
        crate::window::session::adoption::adopt_layout(&mut local, "t2", "space", tab, || {
            "/work".into()
        });
        assert_eq!(expected, Document::capture(&local, None));
    }
}

#[test]
fn adoption_preserves_private_tab_choices_and_shared_container_ids() {
    use crate::{
        layout::{Axis, Node},
        mirror::Document,
        model::{self, Model, Tab},
    };
    let mut models = [Model::default(), Model::default()];
    for model in &mut models {
        let mut tab = Tab::new("tab", "", "p1", "t1");
        tab.root = Node::container("tab", Axis::Column, vec![model::pane("p1", "t1")]);
        model.add_space("space", "", "/work", tab);
    }
    models[0].tab_mut("tab").unwrap().zoomed = Some("p1".into());
    models[0].tab_mut("tab").unwrap().before = vec!["previous".into()];
    for model in &mut models {
        crate::window::session::adoption::adopt_layout(model, "t2", "space", Some("tab"), || {
            "/work".into()
        });
    }
    assert_eq!(
        Document::capture(&models[0], None),
        Document::capture(&models[1], None)
    );
    let tab = models[0].tab("tab").unwrap();
    assert_eq!(tab.focused.as_deref(), Some("p1"));
    assert_eq!(tab.zoomed.as_deref(), Some("p1"));
    assert_eq!(tab.before, ["previous"]);
}

#[test]
fn readoption_does_not_reuse_a_surviving_container_id() {
    use crate::{
        layout::{Axis, Node},
        model::{self, Model, Tab},
    };
    let mut model = Model::default();
    let mut tab = Tab::new("tab", "", "p1", "t1");
    tab.root = Node::container("tab", Axis::Column, vec![model::pane("p1", "t1")]);
    model.add_space("space", "", "/work", tab);
    crate::window::session::adoption::adopt_layout(&mut model, "t2", "space", Some("tab"), || {
        "/work".into()
    });
    let container = crate::window::session::adoption::adoption_id(&Model::default(), "s", "t2");
    assert!(model.tab("tab").unwrap().root.find(&container).is_some());
    crate::window::session::adoption::adopt_layout(&mut model, "t3", "space", Some("tab"), || {
        "/work".into()
    });
    let pane = model.pane_of("t2").unwrap();
    model.remove_pane(&pane);
    assert!(model.tab("tab").unwrap().root.find(&container).is_some());
    let mut tab = Tab::new("other", "", "p4", "t4");
    tab.root = Node::container("other", Axis::Column, vec![model::pane("p4", "t4")]);
    model.add_tab("space", tab);
    crate::window::session::adoption::adopt_layout(
        &mut model,
        "t2",
        "space",
        Some("other"),
        || "/work".into(),
    );
    assert!(model.tab("tab").unwrap().root.find(&container).is_some());
    assert!(
        model
            .tab("other")
            .unwrap()
            .root
            .find(&format!("{container}:1"))
            .is_some()
    );
    let expected = crate::mirror::Document::capture(&model, None);
    crate::window::session::adoption::adopt_layout(
        &mut model,
        "t2",
        "space",
        Some("other"),
        || "/work".into(),
    );
    assert_eq!(expected, crate::mirror::Document::capture(&model, None));
}

#[test]
fn automatic_tabs_append_regardless_of_the_selected_tab() {
    use crate::{
        mirror::Document,
        model::{Model, Tab},
    };
    for label in [None, Some("unknown-tab")] {
        let mut first = Model::default();
        first.add_space("space", "", "/work", Tab::new("one", "", "p1", "t1"));
        first.add_tab_unselected("space", Tab::new("two", "", "p2", "t2"));
        first.add_tab_unselected("space", Tab::new("three", "", "p3", "t3"));

        let mut last = Model::default();
        Document::capture(&first, None).replace(&mut last, None);
        assert!(last.select_tab("three"));

        for model in [&mut first, &mut last] {
            crate::window::session::adoption::adopt_layout(model, "t4", "space", label, || {
                "/work".into()
            });
            let space = model.space("space").unwrap();
            let tabs = space
                .tabs
                .iter()
                .map(|tab| tab.id.as_str())
                .collect::<Vec<_>>();
            assert_eq!(
                tabs,
                ["one", "two", "three", label.unwrap_or("adopt:tb:t4")]
            );
            assert_eq!(space.tabs[3].root.terminals()[0].terminal(), Some("t4"));
        }

        assert_eq!(first.space("space").unwrap().active.as_deref(), Some("one"));
        assert_eq!(
            last.space("space").unwrap().active.as_deref(),
            Some("three")
        );
        assert_eq!(
            Document::capture(&first, None),
            Document::capture(&last, None)
        );
    }
}

#[test]
fn a_finished_terminal_is_not_put_back_in_its_tab() {
    let record = |state: &str| serde_json::json!({ "state": state, "labels": { "herdr.space": "sp1", "herdr.tab": "tb1" } });
    assert!(crate::window::session::adoption::adoptable(
        &record("live"),
        "sp1",
        Some("tb1"),
        None
    ));
    assert!(!crate::window::session::adoption::adoptable(
        &record("finished"),
        "sp1",
        Some("tb1"),
        None
    ));
    assert!(!crate::window::session::adoption::adoptable(
        &record("live"),
        "sp2",
        Some("tb1"),
        None
    ));
    assert!(!crate::window::session::adoption::adoptable(
        &record("live"),
        "sp1",
        Some("tb2"),
        None
    ));
}
