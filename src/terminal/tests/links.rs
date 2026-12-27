use crate::terminal::links::interaction::{LinkCache, LinkQuery};
use serde_json::json;

#[gpui::test]
fn terminal_link_scans_keep_peeks_and_verified_joins_ahead_of_missing_paths(
    cx: &mut gpui::TestAppContext,
) {
    use crate::terminal::TerminalView;
    use crate::terminal::links;
    use crate::terminal::links::interaction::LinkTarget;
    use gpui::*;

    let scratch = crate::test_home();
    let cwd = scratch.path();
    let joined = cwd.join("./abc/defg/x.png");
    std::fs::create_dir_all(joined.parent().unwrap()).unwrap();
    std::fs::write(&joined, "").unwrap();
    let view = cx.new(|cx| TerminalView::attach(crate::core::offline(), "t1".into(), (18, 5), cx));
    view.update(cx, |view, _| {
        view.pane.cwd = Some(cwd.to_owned());
        view.grid.borrow_mut().vt.write(b"./gone.png\r\npeer.test/t7\r\n  see ./abc/de\r\n  fg/x.png ok");
        let hit = |view: &TerminalView, col: f32, row: f32| {
            view.link_at_with(point(px(9.0 * col + 1.0), px(18.0 * row + 1.0)), |path| Some(links::resolve(path, view.pane.cwd.as_deref(), view.address.contains('/'))))
                .map(|(target, _)| target)
        };
        assert!(hit(view, 6.0, 0.0).is_none());

        let rules: Vec<links::Rule> = serde_json::from_value(json!([{"kind":"file","pattern":"."}])).unwrap();
        view.pane.link_handlers.borrow_mut().push(("viewer".into(), rules.into()));
        let pos = point(px(9.0 * 6.0 + 1.0), px(1.0));
        let (pending, query) = view.link_query(pos);
        assert!(pending.is_none(), "unverified candidates are not yet actionable");
        let resolved = query.resolve(|| true);
        let Some((LinkTarget::External(missing), _)) = view.link_at_with(pos, |path| resolved.get(path).cloned()) else {
            panic!("missing link handler after resolution");
        };
        assert_eq!(missing.handlers[0].1, json!({"kind":"file", "raw":"./gone.png", "path":null}));
        assert!(missing.native.is_none());

        view.pane.terminals = std::rc::Rc::new([("peer.test/t7".into(), json!({}))].into_iter().collect());
        assert!(matches!(hit(view, 7.0, 1.0), Some(LinkTarget::Terminal(address)) if address == "peer.test/t7"));
        view.pane.terminals = Default::default();
        assert!(!matches!(hit(view,7.0,1.0),Some(LinkTarget::Terminal(_))));

        let Some(LinkTarget::External(file)) = hit(view, 5.0, 3.0) else { panic!("missing joined link") };
        assert_eq!(file.handlers[0].1["raw"], "./abc/defg/x.png");
        assert_eq!(file.native, Some(links::Target::File(joined)));
    });
}

#[test]
fn link_cache_never_applies_another_hover_or_folder_result() {
    use crate::terminal::*;
    let first = LinkQuery {
        cwd: Some("/first".into()),
        paths: vec!["src/main.rs".into()],
    };
    let second = LinkQuery {
        cwd: Some("/second".into()),
        paths: first.paths.clone(),
    };
    let mut cache = LinkCache::default();
    assert!(
        first.resolve(|| false).is_empty(),
        "a stale hover must not start filesystem checks"
    );
    assert!(cache.request(Some(first.clone())));
    assert!(cache.resolved.is_none());
    assert!(cache.request(Some(second.clone())));
    assert!(!cache.complete(&first, HashMap::new()));
    assert!(cache.resolved.is_none());
    assert!(cache.complete(&second, HashMap::new()));
    assert!(!cache.request(Some(second)));
    assert!(cache.request(None));
    assert!(cache.resolved.is_none());
}
