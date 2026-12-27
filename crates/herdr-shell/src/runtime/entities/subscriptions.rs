use super::{EntityHandle, EntityStore, Record};

use gpui::{App, Subscription, Window};
use gpui_base::{
    CalendarEvent, OtpEvent,
    dock::DockEvent,
    input::InputEvent,
    slider::{SliderEvent, SliderValue},
};
use std::{cell::RefCell, rc::Rc};

type OtpHandler = dyn Fn(&OtpEvent, &mut Window, &mut App);

/// One native subscription per event name. Re-registering replaces only the
/// script handler behind it, so the subscription count stays bounded and GPUI's
/// deferred activation cannot race an old subscription's cancellation.
pub(super) struct OtpSubscription {
    _subscription: Subscription,
    handler: Rc<RefCell<Box<OtpHandler>>>,
}

impl EntityStore {
    pub fn subscribe_calendar(
        &mut self,
        handle: EntityHandle,
        window: &mut Window,
        cx: &mut App,
        handler: impl Fn(&CalendarEvent, &mut Window, &mut App) + 'static,
    ) -> bool {
        let Some(Record::Calendar {
            state,
            subscription,
        }) = self.record_mut(handle)
        else {
            return false;
        };
        *subscription = Some(window.subscribe(
            state,
            cx,
            move |_, event: &CalendarEvent, window, cx| handler(event, window, cx),
        ));
        true
    }

    pub(crate) fn subscribe_dock(
        &mut self,
        handle: EntityHandle,
        window: &mut Window,
        cx: &mut App,
        handler: impl Fn(&DockEvent, &mut Window, &mut App) + 'static,
    ) -> bool {
        let Some(Record::Dock {
            area, subscription, ..
        }) = self.record_mut(handle)
        else {
            return false;
        };
        *subscription = Some(window.subscribe(
            area,
            cx,
            move |_, event: &DockEvent, window, cx| handler(event, window, cx),
        ));
        true
    }

    pub fn subscribe_input(
        &mut self,
        handle: EntityHandle,
        event: InputEventName,
        window: &mut Window,
        cx: &mut App,
        handler: impl Fn(&InputEvent, &mut Window, &mut App) + 'static,
    ) -> bool {
        let listener = move |emitted: &InputEvent, window: &mut Window, cx: &mut App| {
            if event.matches(emitted) {
                handler(emitted, window, cx);
            }
        };
        match self.record_mut(handle) {
            Some(Record::Input {
                state,
                subscriptions,
            }) => subscriptions.push(window.subscribe(state, cx, move |_, event, window, cx| {
                listener(event, window, cx)
            })),
            Some(Record::Textarea {
                state,
                subscriptions,
            }) => subscriptions.push(window.subscribe(state, cx, move |_, event, window, cx| {
                listener(event, window, cx)
            })),
            Some(Record::Editor {
                state,
                subscriptions,
                ..
            }) => subscriptions.push(window.subscribe(state, cx, move |_, event, window, cx| {
                listener(event, window, cx)
            })),
            _ => return false,
        }
        true
    }

    pub fn subscribe_slider(
        &mut self,
        handle: EntityHandle,
        event: SliderEventName,
        window: &mut Window,
        cx: &mut App,
        handler: impl Fn(SliderValue, &mut Window, &mut App) + 'static,
    ) -> bool {
        // Resolved and cloned inside the match so the immutable borrow ends
        // before the subscription is stored through a mutable one.
        let Some(Record::Slider {
            state,
            subscriptions,
        }) = self.record_mut(handle)
        else {
            return false;
        };
        subscriptions.push(window.subscribe(
            state,
            cx,
            move |_, emitted: &SliderEvent, window, cx| {
                if let Some(value) = event.value(emitted) {
                    handler(value, window, cx);
                }
            },
        ));
        true
    }

    pub fn subscribe_otp(
        &mut self,
        handle: EntityHandle,
        event: OtpEventName,
        window: &mut Window,
        cx: &mut App,
        handler: impl Fn(&OtpEvent, &mut Window, &mut App) + 'static,
    ) -> bool {
        let Some(Record::Otp {
            state,
            subscriptions,
        }) = self.record_mut(handle)
        else {
            return false;
        };
        if let Some(subscription) = subscriptions.get_mut(&event) {
            *subscription.handler.borrow_mut() = Box::new(handler);
            return true;
        }
        let handler: Rc<RefCell<Box<OtpHandler>>> = Rc::new(RefCell::new(Box::new(handler)));
        let dispatch = handler.clone();
        let subscription = window.subscribe(state, cx, move |_, emitted: &OtpEvent, window, cx| {
            if event.matches(emitted) {
                dispatch.borrow()(emitted, window, cx);
            }
        });
        subscriptions.insert(
            event,
            OtpSubscription {
                _subscription: subscription,
                handler,
            },
        );
        true
    }
}

// Event parsing, diagnostics and the generated TypeScript declarations must
// advertise exactly the same set of supported names.
macro_rules! event_names {
    ($event:ident { $($kind:ident => $name:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum $event { $($kind),+ }
        impl $event {
            pub const NAMES: &'static [&'static str] = &[$($name),+];

            pub fn from_name(name:&str)->Option<Self> {
                match name {
                    $($name => Some(Self::$kind),)+
                    _ => None,
                }
            }
        }
    };
}

event_names!(InputEventName {
    Change => "change",
    Submit => "submit",
    Focus => "focus",
    Blur => "blur",
    PasteOther => "paste_other",
});

impl InputEventName {
    fn matches(self, event: &InputEvent) -> bool {
        matches!(
            (self, event),
            (Self::Change, InputEvent::Change)
                | (Self::Submit, InputEvent::PressEnter { .. })
                | (Self::Focus, InputEvent::Focus)
                | (Self::Blur, InputEvent::Blur)
                | (Self::PasteOther, InputEvent::PasteWithoutText)
        )
    }
}

event_names!(SliderEventName {
    Change => "change",
    Release => "release",
});

impl SliderEventName {
    fn value(self, event: &SliderEvent) -> Option<SliderValue> {
        match (self, event) {
            (Self::Change, SliderEvent::Change(value))
            | (Self::Release, SliderEvent::Release(value)) => Some(*value),
            _ => None,
        }
    }
}

event_names!(OtpEventName {
    Change => "change",
    Complete => "complete",
    Focus => "focus",
    Blur => "blur",
});

impl OtpEventName {
    fn matches(self, event: &OtpEvent) -> bool {
        matches!(
            (self, event),
            (Self::Change, OtpEvent::Change)
                | (Self::Complete, OtpEvent::Complete)
                | (Self::Focus, OtpEvent::Focus)
                | (Self::Blur, OtpEvent::Blur)
        )
    }
}
