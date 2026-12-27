//! Cache successful descriptions, including null. A cache hit skips JS but
//! materializes under the callback's current owner and layout restrictions.
use crate::{
    ShellRuntime,
    quickjs::{elements::recording::TemporarySpecArena, execution::values::JsonPayload},
    view::{
        dock::{ChromeSlot, DockChrome},
        spec::{CallbackId, SpecArena, SpecId},
    },
};
use gpui::{AnyElement, App, Window};
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
};

const MAX_CHROME_CACHE_ENTRIES: usize = 4_096;

pub(super) struct ScriptChrome {
    runtime: Weak<ShellRuntime>,
    cache: RefCell<HashMap<ChromeSlot, Rc<Description>>>,
}

struct Description {
    handler: CallbackId,
    payload: Value,
    arena: SpecArena,
    root: Option<SpecId>,
}

impl ScriptChrome {
    pub(super) fn new(runtime: &Rc<ShellRuntime>) -> Self {
        Self {
            runtime: Rc::downgrade(runtime),
            cache: RefCell::default(),
        }
    }
}

impl DockChrome for ScriptChrome {
    fn draw(
        &self,
        slot: ChromeSlot,
        handler: CallbackId,
        payload: Value,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let runtime = self.runtime.upgrade()?;
        let call = runtime.layout_callback(handler, window, cx).ok()?;
        // Never hold the cache borrow across a callback or subtree render.
        let cached = self
            .cache
            .borrow()
            .get(&slot)
            .filter(|spec| spec.handler == handler && spec.payload == payload)
            .cloned();
        let spec = match cached {
            Some(spec) => spec,
            None => {
                let spec = runtime.metrics().time_frame_script(|| {
                    let temporary = TemporarySpecArena::enter(&runtime);
                    let root = call
                        .render_element(JsonPayload(&payload))
                        .inspect_err(|error| {
                            tracing::error!("error in a dock chrome handler: {error}")
                        })
                        .ok()?;
                    Some(Rc::new(Description {
                        handler,
                        payload,
                        arena: temporary.finish(),
                        root,
                    }))
                })?;
                let mut cache = self.cache.borrow_mut();
                if cache.len() >= MAX_CHROME_CACHE_ENTRIES && !cache.contains_key(&slot) {
                    cache.clear();
                }
                cache.insert(slot, spec.clone());
                spec
            }
        };
        Some(crate::materialize::materialize_subtree(
            &runtime,
            &spec.arena,
            spec.root?,
            window,
            cx,
        ))
    }
}
