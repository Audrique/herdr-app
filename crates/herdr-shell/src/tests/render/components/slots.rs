use crate::{ShellRuntime, tests::window::blank_window};
use gpui::TestAppContext;

#[gpui::test]
fn nested_typed_panels_replay_on_the_default_test_thread_stack(cx: &mut TestAppContext) {
    use crate::{
        view::snapshot::RenderSnapshot,
        view::spec::{Component, SpecArena},
    };

    cx.update(crate::init);
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let mut arena = SpecArena::new();
    let mut root = arena.push(Component::Text("deepest pane".into()));
    for index in 0..4 {
        for wrapper in [Component::Div, Component::HFlex, Component::VFlex] {
            let outer = arena.push(wrapper);
            arena.attach(outer, root).unwrap();
            root = outer;
        }
        let panel = arena.push(Component::ResizablePanel);
        arena.attach(panel, root).unwrap();
        root = arena.push(Component::Resizable(
            format!("group-{index}"),
            gpui::Axis::Horizontal,
        ));
        arena.attach(root, panel).unwrap();
    }
    let snapshot = RenderSnapshot::new(&runtime, 0, root, arena);
    let expected = snapshot.debug_tree();
    let mut context = blank_window(cx);
    context.update(|window, cx| {
        for _ in 0..2 {
            drop(crate::materialize::materialize(
                &runtime, &snapshot, window, cx,
            ));
        }
    });
    assert_eq!(snapshot.debug_tree(), expected);
}
