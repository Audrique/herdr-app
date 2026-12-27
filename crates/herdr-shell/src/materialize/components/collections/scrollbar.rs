//! The bar and scroll area share a handle by name. Both must look it up
//! during materialization, before GPUI adds ancestor IDs to the state path.

use crate::materialize::MaterializeParts;
use gpui::{
    AnyElement, App, ElementId, IntoElement, ListState, ParentElement, Pixels, Refineable as _,
    ScrollHandle, SharedString, Size, StatefulInteractiveElement, Styled, UniformListScrollHandle,
    Window, div, px,
};
use gpui_base::{ElementExt as _, Scrollbar, ScrollbarAxis, ScrollbarHandle};

use crate::materialize::{warn_ignored_key, warn_unhonoured_a11y};

pub(in crate::materialize) fn scrollbar(
    id: String,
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
    warn_ignored_key(&behavior, "Scrollbar");
    warn_unhonoured_a11y(&behavior, "Scrollbar", &[]);
    if crate::materialize::checking() {
        return div().into_any_element();
    }
    if !states.is_empty() {
        tracing::warn!(
            "state styles on a Scrollbar are ignored; the bar's own colors come from the \
             theme's scrollbar tokens, and the element around it only positions it"
        );
    }

    let target = SharedString::from(id);
    let (bar, viewport) = shared_scroll_position(&ElementId::Name(target.clone()), window, cx)
        .read(cx)
        .bar();
    warn_if_unclaimed(&target, viewport, window, cx);
    let axis = behavior
        .axis
        .map_or(ScrollbarAxis::Both, ScrollbarAxis::from);
    let mut bar = bar
        .id((ElementId::Name(target), axis_name(axis)))
        .axis(axis);

    if let Some(mode) = behavior.scrollbar_mode {
        bar = bar.mode(mode);
    }
    if let Some(scroll_size) = behavior.scroll_size {
        bar = bar.scroll_size(scroll_size);
    }
    if behavior.viewport_from_layout {
        bar = bar.viewport_from_layout();
    }

    let mut frame = div();
    frame.style().refine(&refinement);
    frame.extend(children);
    frame.child(bar).into_any_element()
}

pub(in crate::materialize) fn track_scroll_position<
    E: StatefulInteractiveElement + ParentElement,
>(
    element: E,
    identity: &ElementId,
    owned: Option<crate::runtime::entities::PlainScrollHandle>,
    window: &mut Window,
    cx: &mut App,
) -> E {
    if crate::materialize::checking() {
        return element;
    }
    let mut element = element;
    let handle = if let Some(owned) = owned {
        if let Some(request) = owned.pending.take() {
            let requested = owned.handle.clone();
            element = element.on_prepaint(move |_, window, _| {
                window.on_next_frame(move |window, _| {
                    requested.scroll_to_item(request.index);
                    window.refresh();
                });
            });
        }
        SharedScroll::Handle(owned.handle.clone()).pair(identity, window, cx);
        owned.handle
    } else {
        scroll_position(identity, window, cx)
    };
    element.track_scroll(&handle)
}

fn scroll_position(identity: &ElementId, window: &mut Window, cx: &mut App) -> ScrollHandle {
    let handle = window
        .use_keyed_state((identity.clone(), "scroll-area"), cx, |_, _| {
            ScrollHandle::default()
        })
        .read(cx)
        .clone();
    let shared = shared_scroll_position(identity, window, cx);
    if !matches!(shared.read(cx), SharedScroll::Handle(_)) {
        warn_about_two_scrollers(identity, window, cx);
    }
    shared.update(cx, |shared, _| {
        *shared = SharedScroll::Handle(handle.clone())
    });
    handle
}

fn warn_about_two_scrollers(identity: &ElementId, window: &mut Window, cx: &mut App) {
    let reported =
        window.use_keyed_state((identity.clone(), "scroll-name-collision"), cx, |_, _| {
            false
        });
    if *reported.read(cx) {
        return;
    }
    reported.update(cx, |reported, _| *reported = true);
    tracing::warn!(
        "{identity:?} names both a scroll area and a lazy list; each keeps scrolling, but a \
         Scrollbar of that name drives whichever was described last. Give one of them a name \
         of its own"
    );
}

pub(super) enum SharedScroll {
    Handle(ScrollHandle),
    Uniform(UniformListScrollHandle),
    List(ListState),
}

impl Default for SharedScroll {
    fn default() -> Self {
        Self::Handle(ScrollHandle::default())
    }
}

impl SharedScroll {
    pub(super) fn pair(self, identity: &ElementId, window: &mut Window, cx: &mut App) {
        shared_scroll_position(identity, window, cx).update(cx, |shared, _| *shared = self);
    }

    fn bar(&self) -> (Scrollbar, Size<Pixels>) {
        fn build(handle: &(impl ScrollbarHandle + Clone)) -> (Scrollbar, Size<Pixels>) {
            (Scrollbar::new(handle), handle.viewport_bounds().size)
        }
        match self {
            Self::Handle(handle) => build(handle),
            Self::Uniform(handle) => build(handle),
            Self::List(state) => build(state),
        }
    }
}

fn shared_scroll_position(
    identity: &ElementId,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Entity<SharedScroll> {
    window.use_keyed_state(identity.clone(), cx, |_, _| SharedScroll::default())
}

fn axis_name(axis: ScrollbarAxis) -> &'static str {
    match axis {
        ScrollbarAxis::Vertical => "vertical",
        ScrollbarAxis::Horizontal => "horizontal",
        ScrollbarAxis::Both => "both",
    }
}

#[derive(Default)]
struct ScrollTarget {
    rendered_once: bool,
    reported: bool,
}

fn warn_if_unclaimed(
    target: &SharedString,
    viewport: Size<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let unclaimed = viewport.width <= px(0.) || viewport.height <= px(0.);
    let state = window.use_keyed_state(
        (ElementId::Name(target.clone()), "scroll-target"),
        cx,
        |_, _| ScrollTarget::default(),
    );
    state.update(cx, |state, _| {
        if !state.rendered_once {
            state.rendered_once = true;
        } else if unclaimed && !state.reported {
            state.reported = true;
            tracing::warn!(
                "Scrollbar(\"{target}\") drives nothing: no element with id(\"{target}\") is \
                 scrolling, or the one that is has no size. A bar is paired with its scroll \
                 area by name, and the area owns the scrolling — give it \
                 `.id(\"{target}\").overflow_y_scroll()`. `overflow_y_scrollbar()` is the other \
                 arrangement: it paints its own bar and shares nothing"
            );
        }
    });
}
