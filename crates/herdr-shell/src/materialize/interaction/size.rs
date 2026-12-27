use crate::materialize::checking;
use crate::quickjs::ShellRuntime;
use crate::view::spec::CallbackId;
use gpui::{AnyElement, App, Bounds, IntoElement, Pixels, Window};
use std::cell::Cell;
use std::rc::{Rc, Weak};

pub(in crate::materialize) fn observe_size(
    element: AnyElement,
    identity: gpui::ElementId,
    callback: Option<CallbackId>,
    runtime: &Rc<ShellRuntime>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Some(callback) = callback.filter(|_| !checking()) else {
        return element;
    };
    let last = window
        .use_keyed_state((identity, "size-change"), cx, |_, _| {
            Rc::new(Cell::new(None::<ObservedSize>))
        })
        .read(cx)
        .clone();
    SizeObserver {
        element,
        last,
        callback,
        application: runtime.callback_application_id(callback),
        runtime: Rc::downgrade(runtime),
    }
    .into_any_element()
}

#[derive(Clone, Copy, PartialEq)]
struct ObservedSize {
    application: Option<u64>,
    size: gpui::Size<Pixels>,
}

// Reuse the element's layout node: a full-size canvas child excludes its borders.
struct SizeObserver {
    element: AnyElement,
    last: Rc<Cell<Option<ObservedSize>>>,
    application: Option<u64>,
    callback: CallbackId,
    runtime: Weak<ShellRuntime>,
}

impl gpui::Element for SizeObserver {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, ()) {
        (self.element.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.element.prepaint(window, cx);
        let current = ObservedSize {
            application: self.application,
            size: bounds.size,
        };
        if self.last.replace(Some(current)) != Some(current) {
            let runtime = self.runtime.clone();
            let callback = self.callback;
            window.defer(cx, move |window, cx| {
                if let Some(runtime) = runtime.upgrade() {
                    runtime.dispatch_size_change(callback, bounds.size, window, cx);
                }
            });
        }
    }

    fn paint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.element.paint(window, cx);
    }
}
