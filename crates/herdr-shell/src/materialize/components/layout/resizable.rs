//! A panel's size, limits and visibility must reach the group before GPUI
//! erases its type. Resolve panel children through [`RenderNode::parts`]
//! and let GPUI wrap ordinary elements in default panels.

use crate::materialize::MaterializeParts;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Axis, ElementId, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Refineable as _, SharedString, Styled as _, Window, div,
};
use gpui_base::{ResizablePanel, h_resizable, resizable_panel, v_resizable};

use crate::{
    materialize::{
        Children, NodeParts, RenderNode, dispatch_resize, finish, warn_ignored_key,
        warn_unhonoured_a11y, warn_unsupported, with_active_and_focus, with_hover,
    },
    view::spec::Component,
};

/// The constructor ID keys the panel sizes across frames.
#[inline(never)]
pub(in crate::materialize) fn panel_group(
    specs: RenderNode<'_>,
    id: String,
    axis: Axis,
    parts: Box<MaterializeParts>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        ..
    } = *parts;
    let component = match axis {
        Axis::Horizontal => "h_resizable",
        Axis::Vertical => "v_resizable",
    };
    warn_ignored_key(&behavior, component);
    warn_unhonoured_a11y(&behavior, component, &[]);
    // The orientation is the constructor, exactly as in Rust: there is one
    // `axis` word in the whole script API, and on a group it names something
    // already decided.
    warn_unsupported(component, &[("axis", behavior.axis.is_some())]);

    let name = SharedString::from(id);
    let mut group = match axis {
        Axis::Horizontal => h_resizable(ElementId::Name(name.clone())),
        Axis::Vertical => v_resizable(ElementId::Name(name.clone())),
    };

    for child in specs.ids() {
        group = match specs.component(*child) {
            Some(Component::ResizablePanel) => match specs.parts(*child, window, cx) {
                Some(parts) => group.child(panel(parts)),
                None => group,
            },
            _ => group.child(specs.element(*child, window, cx)),
        };
    }

    if let Some(callback) = behavior.on_resize {
        let runtime = Rc::downgrade(specs.runtime);
        group = group.on_resize(move |state, window, cx| {
            // The script is handed the sizes rather than the state entity: it
            // has no handle for a `ResizableState`, and the sizes are the whole
            // of what the Rust callback is read for. Pixels, in the group's
            // child order.
            let sizes = state
                .read(cx)
                .sizes()
                .iter()
                .map(|size| size.as_f32())
                .collect::<Vec<_>>();
            dispatch_resize(&runtime, callback, sizes, window, cx);
        });
    }

    // The frame the group has no way to be. Named apart from the group's own
    // id so the two never share an element-state slot.
    let frame = div().id(ElementId::Name(SharedString::from(format!(
        "gpui-shell-resizable:{name}"
    ))));
    let frame = with_hover(frame, &states);
    let frame = with_active_and_focus(frame, &states);
    let mut children = Children::new();
    children.push(group.into_any_element());
    finish(frame, refinement, children)
}

/// One panel, built from its description rather than from a finished element.
///
/// `size`, `size_range` and `visible` exist on `ResizablePanel` and nowhere on
/// `AnyElement`, so a panel that arrived through base's `From` impl has already
/// lost them by the time anything here could read them.
fn panel(parts: NodeParts) -> ResizablePanel {
    let NodeParts {
        refinement,
        behavior,
        states,
        children,
    } = parts;
    warn_ignored_key(&behavior, "resizable_panel");
    warn_unhonoured_a11y(&behavior, "resizable_panel", &[]);
    // Like `Switch`, the panel is not an interactive element — it is a sized
    // box around one — so a state style on it has nowhere to land.
    if states.hover.is_some() || states.active.is_some() || states.focus.is_some() {
        tracing::warn!(
            "state styles on a resizable_panel are ignored; style an element inside it instead"
        );
    }

    let mut panel = resizable_panel().visible(behavior.visible.unwrap_or(true));
    if let Some(size) = behavior.panel_size {
        panel = panel.size(size);
    }
    if let Some(range) = behavior.size_range.clone() {
        panel = panel.size_range(range);
    }

    // Not `finish`: the group needs the panel, not an `AnyElement`, which is
    // the whole reason this component reads descriptions.
    panel.style().refine(&refinement);
    panel.extend(children);
    panel
}

/// A `resizable_panel()` that never reached a group.
///
/// Base's panel reads the group's `ResizableState` in its own `render` and
/// panics outright when there is none, so this cannot be built as a panel. The
/// content is kept — a script that lost its resizing should still see its
/// interface — and the mistake is reported rather than crashing the process.
#[inline(never)]
pub(in crate::materialize) fn orphan_panel(parts: Box<MaterializeParts>) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_unhonoured_a11y(&behavior, "resizable_panel", &[]);
    tracing::error!(
        "a resizable_panel() outside an h_resizable()/v_resizable() cannot resize: its size and \
         its drag handle both belong to the group. Rendered as a plain element instead"
    );
    let element = with_hover(div(), &states);
    finish(element, refinement, children)
}
