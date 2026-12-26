//! QuickJS owns script values, scopes and jobs. The GPUI materializer hands
//! it native events and receives owned view descriptions and render snapshots.

pub(crate) mod quickjs;
#[cfg(test)]
pub(crate) use quickjs::ViewType;
pub use quickjs::{LoadedApplication, ShellRuntime, ViewObject};

/// GPUI uses separate press and release events with the same button data.
pub(crate) struct ButtonEvent {
    button: gpui::MouseButton,
    position: gpui::Point<gpui::Pixels>,
    click_count: usize,
    modifiers: gpui::Modifiers,
}
macro_rules! button_event {
    ($event:ty) => {
        impl From<&$event> for ButtonEvent {
            fn from(event: &$event) -> Self {
                Self {
                    button: event.button,
                    position: event.position,
                    click_count: event.click_count,
                    modifiers: event.modifiers,
                }
            }
        }
    };
}
button_event!(gpui::MouseDownEvent);
button_event!(gpui::MouseUpEvent);
