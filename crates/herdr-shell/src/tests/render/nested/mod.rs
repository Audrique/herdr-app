mod cleanup;
mod guards;
mod notify;
mod ownership;
mod updates;

use crate::{
    ScriptView,
    view::spec::{CallbackId, Component, SpecOp},
};
use gpui::{Entity, VisualTestContext};

fn mounted_children(
    context: &mut VisualTestContext,
    view: &Entity<ScriptView>,
) -> Vec<Entity<ScriptView>> {
    context.update(|_, cx| {
        let snapshot = view.read(cx).snapshot().expect("view snapshot");
        snapshot
            .arena()
            .nodes()
            .iter()
            .filter_map(|node| match node.component() {
                Component::ChildView(child) => Some(child.view().clone()),
                _ => None,
            })
            .collect()
    })
}

pub(super) fn mounted_child(
    context: &mut VisualTestContext,
    view: &Entity<ScriptView>,
) -> Entity<ScriptView> {
    let mut children = mounted_children(context, view);
    assert_eq!(children.len(), 1);
    children.pop().unwrap()
}

fn change_callback(
    context: &mut VisualTestContext,
    view: &Entity<ScriptView>,
    target: &str,
) -> CallbackId {
    context.update(|_, cx| {
        let snapshot = view.read(cx).snapshot().expect("view snapshot");
        snapshot
            .arena()
            .nodes()
            .iter()
            .find(|node| matches!(node.component(), Component::Checkbox(id) if id == target))
            .and_then(|node| {
                node.ops().iter().find_map(|op| match op {
                    SpecOp::Callback(crate::view::spec::methods::Event::Change, id) => Some(*id),
                    _ => None,
                })
            })
            .unwrap_or_else(|| panic!("missing on_change for {target}"))
    })
}
