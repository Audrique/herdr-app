use crate::mods::{Request, from_host, new_overlay_id, request, to_host};
use herdr_shell::{HostError, HostModule, HostValue};
use serde_json::Value;
use std::cell::{Cell, RefCell};

thread_local! {
    static FINAL_KILLS: RefCell<Option<(std::sync::Arc<crate::core::Core>, std::time::Instant)>> = const { RefCell::new(None) };
}

/// The event loop stops before queued commands run at quit. Send final terminal
/// kills to the core now, bounded by the same deadline as the mod's cleanup.
pub fn final_cleanup(
    core: std::sync::Arc<crate::core::Core>,
    deadline: std::time::Instant,
    body: impl FnOnce(),
) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            FINAL_KILLS.with_borrow_mut(|slot| {
                slot.take();
            });
        }
    }
    FINAL_KILLS.with_borrow_mut(|slot| {
        assert!(slot.is_none(), "nested final cleanup");
        *slot = Some((core, deadline));
    });
    let _reset = Reset;
    body();
}

struct WhistleInput {
    copy: u64,
    navigation: Value,
    requests: Vec<Request>,
}
thread_local! {
    static WHISTLE_OWNER: Cell<Option<(u64, bool)>> = const { Cell::new(None) };
    static WHISTLE_INPUT: RefCell<Option<WhistleInput>> = const { RefCell::new(None) };
}

pub fn set_whistle_owner(copy: Option<u64>) {
    WHISTLE_OWNER.with(|owner| {
        if owner.get().map(|(id, _)| id) != copy {
            owner.set(copy.map(|id| (id, false)));
        }
    });
}

pub fn whistle_owner() -> Option<u64> {
    WHISTLE_OWNER.with(|owner| owner.get().map(|(id, _)| id))
}

pub fn whistle_normal() -> bool {
    WHISTLE_OWNER.with(|owner| owner.get().is_some_and(|(_, normal)| normal))
}

// Keep the anchor's commands and overlay changes in physical key order. An
// editor opened by one keystroke must own the next one, even before a paint.
// Other copies and asynchronous calls still use the ordinary request queue.
fn input_request(route: Option<u64>, effect: Request) {
    WHISTLE_INPUT.with_borrow_mut(|input| {
        if let Some(input) = input
            && Some(input.copy) == route
        {
            input.requests.push(effect);
        } else {
            request(effect);
        }
    });
}

pub fn whistle_input<R>(
    copy: u64,
    navigation: Value,
    dispatch: impl FnOnce() -> R,
) -> (R, Vec<Request>) {
    WHISTLE_INPUT.with_borrow_mut(|input| {
        *input = Some(WhistleInput {
            copy,
            navigation,
            requests: Vec::new(),
        })
    });
    let result = dispatch();
    let input = WHISTLE_INPUT.with_borrow_mut(Option::take).unwrap();
    (result, input.requests)
}

pub(super) fn bind(module: HostModule, route: Option<u64>) -> HostModule {
    module
        .function("whistleKeybindings", move |_| {
            if route.is_none() || whistle_owner() != route {
                return Ok(HostValue::Null);
            }
            Ok(crate::keys::source::snapshot()
                .map(|doc| to_host(&doc))
                .unwrap_or(HostValue::Null))
        })
        .function("whistleInputMode", move |a| {
            let mode = WHISTLE_OWNER.with(|owner| {
                let (id, current) = owner.get().filter(|(id, _)| Some(*id) == route)?;
                let normal = a.get(0).and_then(HostValue::as_bool).unwrap_or(current);
                owner.set(Some((id, normal)));
                Some(if normal { "whistle" } else { "type" })
            });
            Ok(mode.map(HostValue::from).unwrap_or(HostValue::Null))
        })
        .function("whistlePaneNavigation", move |_| {
            Ok(WHISTLE_INPUT.with_borrow(|input| {
                input
                    .as_ref()
                    .filter(|input| Some(input.copy) == route)
                    .map(|input| to_host(&input.navigation))
                    .unwrap_or(HostValue::Null)
            }))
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
                input_request(route, Request::Run { name, args });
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
            input_request(
                route,
                Request::OpenOverlay {
                    id: id.clone(),
                    spec,
                },
            );
            Ok(id.into())
        })
        .function("closeOverlay", move |a| {
            input_request(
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

    use serde_json::json;
    #[test]
    fn whistle_dispatch_keeps_overlay_focus_changes_in_command_order() {
        let (_, effects) = whistle_input(7, Value::Null, || {
            input_request(
                Some(7),
                Request::Run {
                    name: "pane.focus".into(),
                    args: Value::Null,
                },
            );
            input_request(
                Some(7),
                Request::OpenOverlay {
                    id: "edit".into(),
                    spec: json!({"mod": "nix-space-edit"}),
                },
            );
            input_request(Some(7), Request::CloseOverlay { id: "edit".into() });
        });
        assert!(matches!(effects.as_slice(), [
        Request::Run { name, .. },
        Request::OpenOverlay { id, .. },
        Request::CloseOverlay { id: closed },
    ] if name == "pane.focus" && id == "edit" && closed == id));
        assert!(WHISTLE_INPUT.with_borrow(|input| input.is_none()));
    }
}
