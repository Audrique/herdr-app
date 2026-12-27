//! Layout uses a temporary description arena. Click handlers belong to the
//! containing list so a scroll cannot accumulate a new callback per row.

use crate::{
    materialize::{Behavior, materialize_subtree},
    quickjs::ShellRuntime,
    view::spec::{CallbackId, ListSpec},
};
use gpui::{
    AnyElement, App, Bounds, ElementId, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    canvas, div,
};
use std::{
    cell::Cell,
    ops::Range,
    rc::{Rc, Weak},
};

pub(super) struct Rows {
    runtime: Weak<ShellRuntime>,
    get_key: CallbackId,
    render_items: CallbackId,
    click: Option<CallbackId>,
    secondary_click: Option<CallbackId>,
}

impl Rows {
    pub(super) fn new(runtime: &Rc<ShellRuntime>, spec: &ListSpec, behavior: &Behavior) -> Self {
        Self {
            runtime: Rc::downgrade(runtime),
            get_key: spec.get_key,
            render_items: spec.render_items,
            click: behavior.on_item_click,
            secondary_click: behavior.on_item_secondary_click,
        }
    }

    pub(super) fn render(
        &self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let Some(runtime) = self.runtime.upgrade() else {
            return Vec::new();
        };
        runtime.metrics().time_frame_script(|| {
            let Some(described) =
                runtime.render_virtual_items(self.render_items, self.get_key, range, window, cx)
            else {
                return Vec::new();
            };
            described
                .rows
                .into_iter()
                .map(|(root, key)| {
                    let item = materialize_subtree(&runtime, &described.arena, root, window, cx);
                    self.clickable(item, key)
                })
                .collect()
        })
    }

    fn clickable(&self, item: AnyElement, key: String) -> AnyElement {
        if self.click.is_none() && self.secondary_click.is_none() {
            return item;
        }
        let mut row = div()
            .id(ElementId::Name(SharedString::from(format!(
                "gpui-shell-virtual-item:{key}"
            ))))
            .size_full();
        if let Some(callback) = self.secondary_click {
            let runtime = self.runtime.clone();
            let key = key.clone();
            let bounds = Rc::new(Cell::new(None::<Bounds<Pixels>>));
            let writer = Rc::clone(&bounds);
            row = row
                // Captured at paint rather than prepaint, and attached before the
                // row's content. Paint runs once, for the box that is actually on
                // screen, where a prepaint capture also sees the passes that only
                // measure. And an absolute child with no inset sits at its static
                // position -- where it would have been in flow -- so placed after
                // the content it would land one row down, and report a press ten
                // pixels into a row as thirty pixels above it.
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, _, _| writer.set(Some(bounds)),
                    )
                    .absolute()
                    .size_full(),
                )
                .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    if let Some(runtime) = runtime.upgrade() {
                        runtime.dispatch_item_mouse_button(
                            callback,
                            &key,
                            event.into(),
                            bounds.get(),
                            window,
                            cx,
                        );
                    }
                });
        }
        row = row.child(item);
        if let Some(callback) = self.click {
            let runtime = self.runtime.clone();
            row = row.on_click(move |_, window, cx| {
                if let Some(runtime) = runtime.upgrade() {
                    runtime.dispatch_item_key(callback, &key, window, cx);
                }
            });
        }
        row.into_any_element()
    }
}
