use super::*;

#[test]
fn folders_name_as_in_herdr_on_every_system() {
    assert_eq!(folder_name("/home/can", "/home/can"), "~");
    assert_eq!(folder_name("/home/can/", "/home/can"), "~");
    assert_eq!(
        folder_name("/Users/can/Projects/herdr", "/Users/can"),
        "herdr"
    );
    assert_eq!(folder_name("/", "/home/can"), "/");
    assert_eq!(folder_name("", "/home/can"), "~");
    assert_eq!(folder_name(r"C:\Users\can\src\api", r"C:\Users\can"), "api");
    assert_eq!(
        folder_name(r"\\?\C:\Users\can\src\api\", r"C:\Users\can"),
        "api"
    );
    assert_eq!(folder_name("C:/Users/can/src/web", r"C:\Users\can"), "web");
}

#[test]
fn unnamed_spaces_follow_their_first_terminal_and_tabs_count() {
    let mut m = Model::default();
    m.add_space("p1", "", "/home/me", Tab::new("c1", "", "x1", "t1"));
    m.add_tab("p1", Tab::new("c2", "review", "x2", "t2"));
    m.add_tab("p1", Tab::new("c3", "", "x3", "t3"));
    let p = m.space("p1").unwrap().clone();
    assert_eq!(m.space_name(&p, "/home/me"), "~");
    m.pane_folders.insert("x1".into(), "/src/notes".into());
    assert_eq!(m.space_name(&p, "/home/me"), "notes");
    m.folder_info.insert(
        "t1".into(),
        FolderInfo {
            top: "/src/herdr".into(),
            branch: Some("main".into()),
        },
    );
    assert_eq!(m.space_name(&p, "/home/me"), "herdr");
    let names: Vec<String> = p.tabs.iter().map(|c| p.tab_name(c)).collect();
    assert_eq!(
        names.iter().map(String::as_str).collect::<Vec<_>>(),
        ["1", "review", "3"]
    );
    m.space_mut("p1").unwrap().name = "api".into();
    assert_eq!(m.space_name(m.space("p1").unwrap(), "/home/me"), "api");
}

#[test]
fn tab_move_refuses_panes_and_containers_and_leaves_the_tabs_alone() {
    let mut m = Model::default();
    m.add_space("s1", "api", "/src", Tab::new("c1", "", "x1", "t1"));
    m.split("x1", crate::layout::Axis::Column, "x2", "t2");
    m.add_tab("s1", Tab::new("c2", "", "x3", "t3"));
    // The column split wraps x1 and x2 in a container of their own, inside the tab's root.
    let inner = &m.tab("c1").unwrap().root.children()[0];
    assert!(!inner.is_pane() && inner.id != "c1");
    let container = inner.id.clone();
    let tabs = |m: &Model| {
        m.space("s1")
            .unwrap()
            .tabs
            .iter()
            .map(|c| c.id.clone())
            .collect::<Vec<_>>()
    };
    for id in ["x1", "x3", container.as_str(), "s1", "nope"] {
        assert!(!m.move_tab(id, 2), "{id}");
        assert_eq!(tabs(&m), ["c1", "c2"], "{id}");
    }
    assert!(m.move_tab("c2", 1));
    assert_eq!(tabs(&m), ["c2", "c1"]);
    assert!(m.move_tab("c2", 9));
    assert_eq!(tabs(&m), ["c1", "c2"]);
}

#[test]
fn shift_tab_steps_over_the_shown_tabs_and_wraps() {
    let mut m = Model::default();
    m.add_space("s1", "api", "/src", Tab::new("c1", "", "x1", "t1"));
    for (c, x) in [("c2", "x2"), ("c3", "x3"), ("c4", "x4")] {
        m.add_tab("s1", Tab::new(c, "", x, "t"));
    }
    let tabs = |m: &Model| {
        m.space("s1")
            .unwrap()
            .tabs
            .iter()
            .map(|c| c.id.clone())
            .collect::<Vec<_>>()
    };
    assert!(m.shift_tab("c2", 1));
    assert_eq!(tabs(&m), ["c1", "c3", "c2", "c4"]);
    assert!(m.shift_tab("c2", -1));
    assert_eq!(tabs(&m), ["c1", "c2", "c3", "c4"]);
    // Past either end: to the other end.
    assert!(m.shift_tab("c4", 1));
    assert_eq!(tabs(&m), ["c4", "c1", "c2", "c3"]);
    assert!(m.shift_tab("c4", -1));
    assert_eq!(tabs(&m), ["c1", "c2", "c3", "c4"]);
    // A settled tab isn't shown, so a step goes past it.
    m.space_mut("s1").unwrap().tabs[2].settled = Some(1);
    assert!(m.shift_tab("c2", 1));
    assert_eq!(tabs(&m), ["c1", "c3", "c4", "c2"]);
    assert!(m.shift_tab("c2", 0));
    assert_eq!(tabs(&m), ["c1", "c3", "c4", "c2"]);
    // Past the end with the settled one before it: to the front.
    assert!(m.shift_tab("c2", 1));
    assert_eq!(tabs(&m), ["c2", "c1", "c3", "c4"]);
    // The settled tab itself moves among the shown ones.
    assert!(m.shift_tab("c3", -1));
    assert_eq!(tabs(&m), ["c2", "c3", "c1", "c4"]);
    // More places than tabs wraps round; i64's ends don't overflow.
    assert!(m.shift_tab("c4", 7));
    assert_eq!(tabs(&m), ["c4", "c2", "c3", "c1"]);
    assert!(m.shift_tab("c4", i64::MAX));
    assert!(m.shift_tab("c4", i64::MIN));
    assert!(!m.shift_tab("x1", 1));
    assert!(!m.shift_tab("nope", 1));
}

pub(super) fn model_with_one() -> Model {
    let mut m = Model::default();
    m.add_space(
        "p1",
        "api",
        "/src/api",
        Tab::new("c1", "fix login", "x1", "t1"),
    );
    m
}

#[test]
fn unshown_spaces_and_unselected_tabs_keep_what_is_shown() {
    let mut m = Model::default();
    m.add_space_unshown("p1", "", "/a", Tab::new("c1", "", "x1", "t1"));
    assert_eq!(
        m.active.as_deref(),
        Some("p1"),
        "with nothing shown, the new space is"
    );
    m.add_space_unshown("p2", "", "/b", Tab::new("c2", "", "x2", "t2"));
    assert_eq!(m.active.as_deref(), Some("p1"));
    assert_eq!(
        m.space("p2").unwrap().active.as_deref(),
        Some("c2"),
        "shown later, it opens on its tab"
    );
    assert!(m.add_tab_unselected("p1", Tab::new("c3", "", "x3", "t3")));
    assert!(m.add_tab_unselected("p2", Tab::new("c4", "", "x4", "t4")));
    assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c1"));
    assert_eq!(m.space("p2").unwrap().active.as_deref(), Some("c2"));
    assert!(m.add_tab_unselected("p1", Tab::new("c5", "", "x5", "t5")));
    let order: Vec<&str> = m
        .space("p1")
        .unwrap()
        .tabs
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    assert_eq!(
        order,
        ["c1", "c3", "c5"],
        "at the end, in the order they came"
    );
    assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c1"));

    let mut stale = Model {
        active: Some("gone".into()),
        ..Model::default()
    };
    stale.add_space_unshown("p9", "", "/c", Tab::new("c9", "", "x9", "t9"));
    assert_eq!(
        stale.active.as_deref(),
        Some("p9"),
        "a stale id shows nothing, so the new space is shown"
    );
}

#[test]
fn settling_the_shown_tab_hands_over_and_showing_it_brings_it_back() {
    let mut m = model_with_one();
    m.add_tab("p1", Tab::new("c2", "docs", "x2", "t2"));
    m.select_tab("c1");
    assert!(m.settle("c1", 5));
    assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c2"));
    assert_eq!(m.tab("c1").unwrap().settled, Some(5));
    // The last unsettled one stays shown, settled.
    assert!(m.settle("c2", 6));
    assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c2"));
    m.select_tab("c1");
    assert_eq!(m.tab("c1").unwrap().settled, None);
}

#[test]
fn new_tabs_go_after_the_selected_one() {
    let mut m = model_with_one();
    m.add_tab("p1", Tab::new("c2", "b", "x2", "t2"));
    m.select_tab("c1");
    m.add_tab("p1", Tab::new("c3", "c", "x3", "t3"));
    let order: Vec<&str> = m.spaces[0].tabs.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(order, ["c1", "c3", "c2"]);
    assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c3"));
}
