use super::SharedScroll;
use crate::{materialize::Behavior, quickjs::ShellRuntime};
use gpui::{App, ElementId, ListAlignment, ListOffset, ListState, Window, px};
use gpui_base::VirtualListScrollHandle;
use std::rc::Rc;

// GPUI can only scroll into measured ground. Draw a few extra rows beyond the viewport.
const LIST_OVERDRAW: gpui::Pixels = px(160.);

pub(super) fn measured(
    runtime: &Rc<ShellRuntime>,
    behavior: &Behavior,
    identity: &ElementId,
    count: usize,
    window: &mut Window,
    cx: &mut App,
) -> ListState {
    let state = window
        .use_keyed_state((identity.clone(), "list-state"), cx, |_, _| {
            ListState::new(count, ListAlignment::Top, LIST_OVERDRAW)
        })
        .read(cx)
        .clone();
    let previous = state.item_count();
    if previous != count {
        state.splice(0..previous, count);
    }
    if let Some(handle) = behavior.virtual_scroll
        && !crate::materialize::checking()
        && let Some(request) = runtime.entities().track_list(handle, &state)
        && request.index < count
    {
        if let Some(offset) = request.offset {
            state.scroll_to(ListOffset {
                item_ix: request.index,
                offset_in_item: crate::runtime::value::scaled_px(offset),
            });
        } else {
            reveal(&state, request.index);
        }
    }
    SharedScroll::List(state.clone()).pair(identity, window, cx);
    state
}

// Unmeasured rows count as zero pixels. Jump if there is no measured path to the target.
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
    } else if state
        .bounds_for_item(index)
        .is_some_and(|bounds| bounds.top() < viewport.top() || bounds.bottom() > viewport.bottom())
    {
        // GPUI can align even a visible row to the bottom when the viewport
        // starts midway through a tall neighbor. Keep it still on focus.
        state.scroll_to_reveal_item(index);
    }
}

pub(super) fn virtualized(
    runtime: &Rc<ShellRuntime>,
    behavior: &Behavior,
    identity: &ElementId,
    window: &mut Window,
    cx: &mut App,
) -> VirtualListScrollHandle {
    let owned = behavior.virtual_scroll.and_then(|handle| {
        let entities = runtime.entities();
        let scroll = entities.virtual_scroll(handle);
        if scroll.is_none() {
            tracing::error!("virtual list scroll handle {handle} is no longer live");
        } else {
            entities.record_scroll_layout(handle);
        }
        scroll
    });

    let scroll = owned.unwrap_or_else(|| {
        window
            .use_keyed_state((identity.clone(), "virtual-list-scroll"), cx, |_, _| {
                VirtualListScrollHandle::new()
            })
            .read(cx)
            .clone()
    });

    SharedScroll::Handle(scroll.base_handle().clone()).pair(identity, window, cx);
    scroll
}
