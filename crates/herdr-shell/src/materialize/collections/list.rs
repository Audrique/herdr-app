//! GPUI measures one row for `uniform_list` and individual rows for `list`.
//! The first asks script for a range, the second for each visible or overdrawn
//! row. The list ID also pairs its scroll position with an explicit scrollbar.

use crate::materialize::MaterializeParts;
use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, Empty, IntoElement, ListAlignment, ListOffset, ListState,
    Refineable as _, SharedString, Styled as _, UniformListScrollHandle, Window, list as gpui_list,
    px, uniform_list,
};

use crate::{
    materialize::{
        collections::{
            scrollbar::{SharedScroll, shared_scroll_position},
            virtual_list::{ItemHandlers, render_range, warn_lazy_list_misuse},
        },
        warn_ignored_key, warn_unhonoured_a11y,
    },
    quickjs::ShellRuntime,
    view::spec::{ListKind, ListSpec},
};

/// How far past the viewport a `list` draws and measures, in pixels.
///
/// GPUI's list can only scroll into what it has measured, and it measures by
/// drawing: with nothing drawn past the viewport, a list whose last drawn row
/// ends exactly at the bottom edge has nowhere to scroll to and never asks
/// for more. A band below the fold keeps a wheel notch or a bar drag inside
/// measured ground, and each frame it moves measures the next band. Kept to
/// a few rows rather than the screenful GPUI's own callers use: every item in
/// the band is a script render per frame, and the whole point of the list is
/// to leave an item a screen away undrawn.
const LIST_OVERDRAW: gpui::Pixels = px(160.);

/// The retained side of a `list`: GPUI's measurements, and the count they were
/// taken for, so a collection that grew or shrank is spliced rather than
/// re-measured from nothing.
struct MeasuredItems {
    state: ListState,
    item_count: usize,
}

/// GPUI counts unmeasured rows as zero pixels when revealing an item.
/// A jump across a gap must start at the requested index. For a nearby
/// move keep the same context by scrolling only the missing distance.
fn reveal(state: &ListState, index: usize) {
    let top = state.logical_scroll_top().item_ix;
    let viewport = state.viewport_bounds();
    if index < top
        || (top..=index).any(|i| {
            state.bounds_for_item(i).is_none_or(|bounds| {
                if i == index {
                    bounds.size.height > viewport.size.height
                } else {
                    bounds.top() >= viewport.bottom()
                }
            })
        })
    {
        state.scroll_to(ListOffset {
            item_ix: index,
            offset_in_item: px(0.),
        });
    } else {
        state.scroll_to_reveal_item(index);
    }
}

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
    let name = match spec.kind() {
        ListKind::Measured => "list",
        ListKind::Uniform => "uniform_list",
    };
    warn_ignored_key(&behavior, name);
    warn_unhonoured_a11y(&behavior, name, &[]);
    warn_lazy_list_misuse(name, &children, &states);
    if spec.kind() == ListKind::Uniform && behavior.virtual_scroll.is_some() {
        tracing::warn!(
            "track_scroll is ignored on a {name}: its scroll position is GPUI's own, filed \
             under the id it was built with, which is where a Scrollbar of that name finds it"
        );
    }

    let identity = ElementId::Name(SharedString::from(spec.id().to_owned()));
    let weak = Rc::downgrade(runtime);
    let get_key = spec.get_key();
    let render_items = spec.render_items();
    let handlers = ItemHandlers {
        click: behavior.on_item_click,
        secondary_click: behavior.on_item_secondary_click,
    };
    let item_count = spec.item_count();

    match spec.kind() {
        ListKind::Uniform => {
            let scroll = window
                .use_keyed_state((identity.clone(), "uniform-list-scroll"), cx, |_, _| {
                    UniformListScrollHandle::new()
                })
                .read(cx)
                .clone();
            shared_scroll_position(&identity.clone(), window, cx).update(cx, |shared, _| {
                *shared = SharedScroll::Uniform(scroll.clone())
            });

            let mut list = uniform_list(identity.clone(), item_count, move |range, window, cx| {
                render_range(&weak, get_key, render_items, handlers, range, window, cx)
            })
            .track_scroll(&scroll)
            // Base's virtual list fills its box unless told otherwise; the
            // same default here, so a list dropped into a sized column shows
            // rows rather than a zero-height strip. The refinement may say
            // otherwise.
            .size_full();
            if let Some(index) = behavior.item_to_measure_index {
                list = list.with_width_from_item(Some(index));
            }
            list.style().refine(&refinement);
            list.into_any_element()
        }
        ListKind::Measured => {
            if behavior.item_to_measure_index.is_some() {
                tracing::warn!(
                    "with_item_to_measure_index is ignored on a list: it measures every item \
                     it draws, so there is no one item the rest are sized from. It is \
                     uniform_list that takes one"
                );
            }
            let retained = window.use_keyed_state((identity.clone(), "list-state"), cx, |_, _| {
                MeasuredItems {
                    state: ListState::new(item_count, ListAlignment::Top, LIST_OVERDRAW),
                    item_count,
                }
            });
            let state = retained.update(cx, |retained, _| {
                if retained.item_count != item_count {
                    // Every item is a new one as far as the measurements go;
                    // what survives is the scroll position, which `reset`
                    // would throw away.
                    retained.state.splice(0..retained.item_count, item_count);
                    retained.item_count = item_count;
                }
                retained.state.clone()
            });
            if let Some(handle) = behavior.virtual_scroll
                && !crate::materialize::checking()
                && let Some(index) = runtime.entities().track_list(handle, &state)
                && index < item_count
            {
                reveal(&state, index);
            }
            shared_scroll_position(&identity.clone(), window, cx)
                .update(cx, |shared, _| *shared = SharedScroll::List(state.clone()));

            let mut list = gpui_list(state, move |index, window, cx| {
                render_range(
                    &weak,
                    get_key,
                    render_items,
                    handlers,
                    index..index + 1,
                    window,
                    cx,
                )
                .into_iter()
                .next()
                .unwrap_or_else(|| Empty.into_any_element())
            })
            .size_full();
            list.style().refine(&refinement);
            list.into_any_element()
        }
    }
}
