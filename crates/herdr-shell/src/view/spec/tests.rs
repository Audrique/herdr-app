use super::*;

#[test]
fn rejected_attachments_leave_the_child_available() {
    let mut arena = SpecArena::new();
    let root = arena.push(Component::VFlex);
    let nested = arena.push(Component::Div);
    let body = arena.push(Component::Text("body".into()));
    arena.attach(root, nested).unwrap();
    assert_eq!(
        arena.push_op(nested, SpecOp::Slot(Slot::Content, body)),
        Err(SpecError::AlreadyParented { component: "div" }),
    );
    arena
        .push_op(root, SpecOp::Slot(Slot::Content, body))
        .unwrap();
    assert_eq!(
        arena.debug_tree(root),
        "v_flex\n  @content\n    text \"body\"\n  div\n"
    );
}

#[test]
fn a_style_collector_accepts_calls_but_cannot_be_reused() {
    let mut arena = SpecArena::new();
    let parent = arena.push(Component::Div);
    let state = arena.push(Component::Div);
    arena
        .push_op(parent, SpecOp::StateStyle(StateStyle::Hover, state))
        .unwrap();
    arena.push_op(state, SpecOp::NullaryStyle(0)).unwrap();
    assert_eq!(arena.attach(parent, state), Err(SpecError::Claimed));
    assert_eq!(
        arena.push_op(parent, SpecOp::Slot(Slot::Content, state)),
        Err(SpecError::Claimed)
    );
}

#[test]
fn each_returned_row_consumes_a_live_root() {
    let mut arena = SpecArena::new();
    let row = arena.push(Component::Div);
    assert_eq!(arena.take_root(row).map(SpecRoot::into_id), Ok(row));
    assert_eq!(arena.take_root(row), Err(SpecError::AlreadyReturned));
    arena.reset();
    assert_eq!(arena.take_root(row), Err(SpecError::Expired));
}
