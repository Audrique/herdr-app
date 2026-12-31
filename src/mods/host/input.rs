use super::WindowHost;
use crate::mods::{Request, from_host, new_overlay_id, set_shared, to_host};
use herdr_shell::{HostError, HostModule, HostValue};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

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

#[derive(Default)]
pub(super) struct Dispatch {
    active: RefCell<Option<Keystroke>>,
    closing: RefCell<Option<(std::sync::Arc<crate::core::Core>, std::time::Instant)>>,
    presentation: Cell<u64>,
}

struct Keystroke {
    copy: u64,
    navigation: Value,
    requests: Vec<Request>,
}

impl WindowHost {
    // A key runs synchronously and can overtake a tick that's still in the
    // queue. An older publication must never put a dismissed view back.
    pub fn current_presentation(&self, anchor: u64, generation: u64) -> bool {
        self.keyboard.owner() == Some(anchor) && self.input.presentation.get() == generation
    }

    // At quit the event loop stops before the next queued kill. The same
    // deadline bounds the synchronous Core call and the mod's cleanup.
    pub fn final_cleanup(
        &self,
        core: std::sync::Arc<crate::core::Core>,
        deadline: std::time::Instant,
        body: impl FnOnce(),
    ) {
        scoped(&self.input.closing, (core, deadline), body);
    }

    // All effects of a physical key must run before the next key, even before
    // repaint. Asynchronous effects and other copies use the ordinary queue.
    fn request(&self, route: Option<u64>, effect: Request) {
        if let Some(active) = self.input.active.borrow_mut().as_mut()
            && Some(active.copy) == route
        {
            active.requests.push(effect);
        } else {
            self.post(effect);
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
        let (result, key) = scoped(&self.input.active, key, dispatch);
        (result, key.requests)
    }
}

pub(super) fn bind(module: HostModule, route: Option<u64>, owner: Rc<WindowHost>) -> HostModule {
    let bindings = owner.keyboard.clone();
    let shortcuts = owner.shortcuts.clone();
    let mode = owner.keyboard.clone();
    let current = owner.clone();
    let publish = owner.clone();
    let run = owner.clone();
    let open = owner.clone();
    module
        .function("whistleKeybindings", move |_| {
            if route.is_none() || bindings.owner() != route {
                return Ok(HostValue::Null);
            }
            Ok(shortcuts
                .client()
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
                .input
                .active
                .borrow()
                .as_ref()
                .filter(|input| Some(input.copy) == route)
                .map(|input| to_host(&input.navigation))
                .unwrap_or(HostValue::Null))
        })
        .function("setShared", move |a| {
            let key = a.string(0)?;
            let value = from_host(a.value(1)?);
            // Capture the anchor's transition before the next key can switch
            // to TYPE. A saved value or a publication in another window must
            // never put this window into fullscreen.
            if key == "whistle"
                && let Some(anchor) = route.filter(|id| publish.keyboard.owner() == Some(*id))
            {
                let target = value.get("fullscreen").filter(|_| {
                    value["v"] == 1 && value["enabled"] == true && value["inert"].is_null()
                });
                let generation = publish.input.presentation.get().wrapping_add(1);
                publish.input.presentation.set(generation);
                publish.request(
                    route,
                    Request::WhistleFullscreen {
                        anchor,
                        generation,
                        target: target.cloned(),
                    },
                );
            }
            set_shared(key.to_owned(), value);
            Ok(HostValue::Null)
        })
        .function("run", move |a| {
            let name = a.string(0)?.to_owned();
            let args = a.get(1).map(from_host).unwrap_or(Value::Null);
            if let Some(command) = crate::commands::find(&name) {
                crate::commands::validate_args(command, &args).map_err(HostError::new)?;
            }
            let final_kill = (name == "terminal.kill")
                .then(|| run.input.closing.borrow().clone())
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
            owner.request(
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
        let owner = WindowHost::channel(Default::default()).0;
        let (_, effects) = owner.dispatch(7, "first".into(), || {
            owner.request(Some(7), close("before"));
            let (_, inner) = owner.dispatch(9, "second".into(), || {
                owner.request(Some(9), close("inner"));
            });
            assert!(matches!(inner.as_slice(), [Request::CloseOverlay { id }] if id == "inner"));
            assert!(
                owner
                    .input
                    .active
                    .borrow()
                    .as_ref()
                    .is_some_and(|active| active.navigation == "first")
            );
            owner.request(Some(7), close("after"));
        });
        assert!(matches!(effects.as_slice(), [
                Request::CloseOverlay { id: first },
                Request::CloseOverlay { id: last },
            ] if first == "before" && last == "after"));
    }
}
