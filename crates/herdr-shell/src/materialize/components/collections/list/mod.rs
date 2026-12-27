mod rows;
mod scroll;

use super::scrollbar::SharedScroll;
use crate::{
    materialize::{MaterializeParts, warn_ignored_key, warn_unhonoured_a11y},
    quickjs::ShellRuntime,
    view::spec::{ListLayout, ListSpec},
};
use gpui::{
    AnyElement, App, Axis, Context, ElementId, Empty, IntoElement, Refineable as _, Styled as _,
    UniformListScrollHandle, Window, list as gpui_list, uniform_list,
};
use gpui_base::{h_virtual_list, v_virtual_list};
use rows::Rows;
use std::{ops::Range, rc::Rc};

#[inline(never)]
pub(in crate::materialize) fn list(
    runtime: &Rc<ShellRuntime>,
    spec: &ListSpec,
    parts: Box<MaterializeParts>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    let name = spec.layout.name();
    warn_ignored_key(&behavior, name);
    warn_unhonoured_a11y(&behavior, name, &[]);
    if !children.is_empty() {
        tracing::warn!("children are dropped on a {name}. The item renderer supplies the rows");
    }
    if !states.is_empty() {
        tracing::warn!("state styles are ignored on a {name}. Put them on the rows or a parent");
    }
    let identity = ElementId::Name(spec.id.clone());
    let rows = Rows::new(runtime, spec, &behavior);
    match &spec.layout {
        ListLayout::Uniform(count) => {
            if behavior.virtual_scroll.is_some() {
                tracing::warn!(
                    "track_scroll is ignored on a uniform_list. Use a Scrollbar with the list's id"
                );
            }
            let scroll = window
                .use_keyed_state((identity.clone(), "uniform-list-scroll"), cx, |_, _| {
                    UniformListScrollHandle::new()
                })
                .read(cx)
                .clone();
            SharedScroll::Uniform(scroll.clone()).pair(&identity, window, cx);
            let mut list = uniform_list(identity, *count, move |range, window, cx| {
                rows.render(range, window, cx)
            })
            .track_scroll(&scroll)
            .size_full()
            .with_width_from_item(behavior.item_to_measure_index);
            list.style().refine(&refinement);
            list.into_any_element()
        }
        ListLayout::Measured(count) => {
            if behavior.item_to_measure_index.is_some() {
                tracing::warn!(
                    "with_item_to_measure_index is ignored on a list. GPUI measures each visible item"
                );
            }
            let state = scroll::measured(runtime, &behavior, &identity, *count, window, cx);
            let mut list = gpui_list(state, move |index, window, cx| {
                rows.render(index..index + 1, window, cx)
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| Empty.into_any_element())
            })
            .size_full();
            list.style().refine(&refinement);
            list.into_any_element()
        }
        ListLayout::Virtual { axis, sizes } => {
            let scroll = scroll::virtualized(runtime, &behavior, &identity, window, cx);
            // GPUI needs a view for layout. Borrowing ScriptView again here would reenter it.
            let host = window.use_keyed_state((identity.clone(), "virtual-list"), cx, |_, _| Empty);
            let describe =
                move |_: &mut Empty,
                      range: Range<usize>,
                      window: &mut Window,
                      cx: &mut Context<Empty>| rows.render(range, window, cx);
            let mut list = match axis {
                Axis::Vertical => v_virtual_list(host, identity, sizes.clone(), describe),
                Axis::Horizontal => h_virtual_list(host, identity, sizes.clone(), describe),
            }
            .track_scroll(&scroll);
            if let Some(index) = behavior.item_to_measure_index {
                list = list.with_item_to_measure_index(index);
            }
            list.style().refine(&refinement);
            list.into_any_element()
        }
    }
}
