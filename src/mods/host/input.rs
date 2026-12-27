use crate::mods::{Request, from_host, new_overlay_id, request, to_host};
use herdr_shell::{HostError, HostModule, HostValue};
use serde_json::Value;
use std::{cell::RefCell, rc::Rc};

thread_local! {
    static FINAL_KILLS: RefCell<Option<(std::sync::Arc<crate::core::Core>, std::time::Instant)>> = const { RefCell::new(None) };
}

// Nested calls and early unwinding must restore the surrounding dispatch.
fn scoped<T, R>(slot: &RefCell<Option<T>>, value: T, body: impl FnOnce() -> R) -> (R, T) {
    struct Restore<'a, T>(&'a RefCell<Option<T>>, Option<T>);
    impl<T> Drop for Restore<'_, T> {
        fn drop(&mut self) {
            self.0.replace(self.1.take());
        }
    }
    let _restore = Restore(slot, slot.replace(Some(value)));
    let result = body();
    (result, slot.take().expect("active dispatch"))
}

/// The event loop stops before queued commands run at quit. Send final terminal
/// kills to the core now, bounded by the same deadline as the mod's cleanup.
pub fn final_cleanup(
    core: std::sync::Arc<crate::core::Core>,
    deadline: std::time::Instant,
    body: impl FnOnce(),
) {
    FINAL_KILLS.with(|kills| {
        assert!(kills.borrow().is_none(), "nested final cleanup");
        scoped(kills, (core, deadline), body);
    });
}

#[derive(Default)]
pub struct Whistle {
    pub keyboard: Rc<crate::keys::KeyboardMode>,
    active: RefCell<Option<Keystroke>>,
}

struct Keystroke {
    copy: u64,
    navigation: Value,
    requests: Vec<Request>,
}

impl Whistle {
    // All effects of a physical key must run before the next key, even before
    // repaint. Asynchronous effects and other copies use the ordinary queue.
    fn request(&self, route: Option<u64>, effect: Request) {
        if let Some(active) = self.active.borrow_mut().as_mut()
            && Some(active.copy) == route
        {
            active.requests.push(effect);
        } else {
            request(effect);
        }
    }

    pub fn dispatch<R>(
        &self,
        copy: u64,
        navigation: Value,
        dispatch: impl FnOnce() -> R,
    ) -> (R, Vec<Request>) {
        let key = Keystroke {
            copy,
            navigation,
            requests: Vec::new(),
        };
        let (result, key) = scoped(&self.active, key, dispatch);
        (result, key.requests)
    }
}

pub(super) fn bind(module: HostModule, route: Option<u64>, whistle: Rc<Whistle>) -> HostModule {
    let bindings = whistle.keyboard.clone();
    let mode = whistle.keyboard.clone();
    let current = whistle.clone();
    let run = whistle.clone();
    let open = whistle.clone();
    module
        .function("whistleKeybindings", move |_| {
            if route.is_none() || bindings.owner() != route {
                return Ok(HostValue::Null);
            }
            Ok(crate::keys::source::snapshot()
                .map(|doc| to_host(&doc))
                .unwrap_or(HostValue::Null))
        })
        .function("whistleInputMode", move |a| {
            let change = a.get(0).and_then(HostValue::as_bool);
            Ok(match route.and_then(|id| mode.mode_for(id, change)) {
                Some(true) => HostValue::from("whistle"),
                Some(false) => HostValue::from("type"),
                None => HostValue::Null,
            })
        })
        .function("whistlePaneNavigation", move |_| {
            Ok(current
                .active
                .borrow()
                .as_ref()
                .filter(|input| Some(input.copy) == route)
                .map(|input| to_host(&input.navigation))
                .unwrap_or(HostValue::Null))
        })
        .function("run", move |a| {
            let name = a.string(0)?.to_owned();
            let args = a.get(1).map(from_host).unwrap_or(Value::Null);
            if let Some(command) = crate::commands::find(&name) {
                crate::commands::validate_args(command, &args).map_err(HostError::new)?;
            }
            let final_kill = (name == "terminal.kill")
                .then(|| FINAL_KILLS.with_borrow(Clone::clone))
                .flatten();
            if let Some((core, deadline)) = final_kill {
                if let Err(error) = core.call_timeout(
                    &name,
                    args,
                    deadline.saturating_duration_since(std::time::Instant::now()),
                ) {
                    tracing::warn!("final terminal.kill: {error:#}");
                }
            } else {
                run.request(route, Request::Run { name, args });
            }
            Ok(HostValue::Null)
        })
        .function("openOverlay", move |a| {
            let mut spec = from_host(a.value(0)?);
            if spec.get("mod").is_none()
                && let Some(old) = spec.get("piece").cloned()
            {
                spec["mod"] = old;
            }
            if spec.get("mod").and_then(Value::as_str).is_none()
                && !spec.get("layout").is_some_and(Value::is_object)
            {
                return Err(HostError::new(
                    "openOverlay needs { mod: \"<folder>\" } or { layout: {...} }",
                ));
            }
            let id = new_overlay_id();
            open.request(
                route,
                Request::OpenOverlay {
                    id: id.clone(),
                    spec,
                },
            );
            Ok(id.into())
        })
        .function("closeOverlay", move |a| {
            whistle.request(
                route,
                Request::CloseOverlay {
                    id: a.string(0)?.to_owned(),
                },
            );
            Ok(HostValue::Null)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_key_dispatch_restores_the_original_queue_and_navigation() {
        let close = |id: &str| Request::CloseOverlay { id: id.to_owned() };
        let whistle = Whistle::default();
        let (_, effects) = whistle.dispatch(7, "first".into(), || {
            whistle.request(Some(7), close("before"));
            let (_, inner) = whistle.dispatch(9, "second".into(), || {
                whistle.request(Some(9), close("inner"));
            });
            assert!(matches!(inner.as_slice(), [Request::CloseOverlay { id }] if id == "inner"));
            assert!(
                whistle
                    .active
                    .borrow()
                    .as_ref()
                    .is_some_and(|active| active.navigation == "first")
            );
            whistle.request(Some(7), close("after"));
        });
        assert!(matches!(effects.as_slice(), [
                Request::CloseOverlay { id: first },
                Request::CloseOverlay { id: last },
            ] if first == "before" && last == "after"));
    }
}
