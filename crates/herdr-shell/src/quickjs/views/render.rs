use crate::quickjs::elements::element_id;
use crate::quickjs::elements::recording::{SnapshotRecording, TemporarySpecArena};
use crate::quickjs::execution::callback::Callback;
use crate::quickjs::execution::context::{ContextBinding, context_object};
use crate::quickjs::execution::tasks;
use crate::quickjs::execution::values::{self, JsonPayload};
use crate::quickjs::{ShellRuntime, ViewObject};
use crate::runtime::scope;
use crate::runtime::scope::ScopePhase;
use crate::view::ScriptView;
use crate::view::snapshot::RenderSnapshot;
use crate::view::spec::{CallbackId, ItemSpecs, SpecArena, SpecId};
use anyhow::Result;
use gpui::{App, Entity, Window};
use rquickjs::function::This;
use rquickjs::{Exception, Function, IntoJs, Object, Value};
use smallvec::SmallVec;
use std::collections::HashSet;
use std::rc::Rc;

impl Callback<'_> {
    pub(in crate::quickjs) fn render_element(
        &self,
        payload: impl for<'js> IntoJs<'js>,
    ) -> Result<Option<SpecId>> {
        self.invoke(|ctx, handler, context| {
            let value: Value = handler.call((payload, context))?;
            if value.is_null() || value.is_undefined() {
                Ok(None)
            } else {
                element_id(ctx, &value).map(Some)
            }
        })
    }
}

impl ShellRuntime {
    /// Freeze one description with its callbacks. Only dirty views enter
    /// the VM. A failed render leaves the previous snapshot usable.
    pub(crate) fn build_snapshot(
        self: &Rc<Self>,
        object: &ViewObject,
        view: Option<Entity<ScriptView>>,
        policy: Rc<crate::host::policy::Policy>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<RenderSnapshot> {
        crate::materialize::theme_tokens::sync(cx);
        self.arena.borrow_mut().reset();
        let recording = SnapshotRecording::begin(self);
        let mut render = || {
            self.metrics.time_script_render(|| {
                let (_guard, generation) = scope::enter_with_application(
                    self,
                    window,
                    cx,
                    ScopePhase::Render,
                    view.clone(),
                    policy.clone(),
                    object.application_generation(),
                );
                self.call_render(object, generation)
            })
        };
        let root = if object.jit_warm.get() {
            render()
        } else {
            self.with_jit_suspended(render)
        };
        let snapshot = match root {
            Ok(root) => {
                object.jit_warm.set(true);
                let arena = std::mem::take(&mut *self.arena.borrow_mut());
                Ok(recording.publish(root, arena))
            }
            Err(error) => {
                drop(recording);
                self.arena.borrow_mut().reset();
                Err(error)
            }
        };
        // Promise jobs can reenter GPUI. Defer them until the event loop,
        // including jobs scheduled before a render threw.
        if let Some(view) = view {
            tasks::drain_after_render(self, view, policy, window, cx);
        }
        snapshot
    }

    /// Runs the script and returns the element description as text.
    ///
    /// The description is plain data, so interface structure can be asserted in
    /// tests that never paint a frame. This runs the script; to read a
    /// description that has already been built, use
    /// [`RenderSnapshot::debug_tree`] instead — that path never enters the VM.
    #[cfg(test)]
    pub(crate) fn render_to_spec(
        self: &Rc<Self>,
        object: &ViewObject,
        view: Option<Entity<ScriptView>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<String> {
        let policy = view
            .as_ref()
            .map(|view| view.read(cx).policy())
            .unwrap_or_else(crate::host::policy::default);
        Ok(self
            .build_snapshot(object, view, policy, window, cx)?
            .debug_tree())
    }

    /// Describe only the visible rows. As with dock chrome, layout uses an
    /// isolated arena and prohibits notifications and retained state. Never
    /// drain promise jobs here since they can reenter GPUI during layout.
    pub(crate) fn render_virtual_items(
        self: &Rc<Self>,
        id: CallbackId,
        get_key: CallbackId,
        range: std::ops::Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<ItemSpecs> {
        let key_entry = self.callbacks.borrow().get(get_key)?;
        let call = self.layout_callback(id, window, cx).ok()?;
        let temporary = TemporarySpecArena::enter(self);

        let described = call.invoke(|ctx, handler, context| {
            let key_handler = key_entry.value.restore(ctx)?;
            let payload = Object::new(ctx.clone())?;
            payload.set("start", range.start)?;
            payload.set("end", range.end)?;
            let produced: Value = handler.call((payload, context))?;
            let items = produced.into_array().ok_or_else(|| {
                Exception::throw_type(
                    ctx,
                    "a virtual list's item renderer must return an array of elements, one per item in the range it was given",
                )
            })?;
            values::require_array_len(ctx, &items, range.len())?;
            let mut roots = SmallVec::<[SpecId; 16]>::new();
            for index in 0..range.len() {
                roots.push(element_id(ctx, &items.get(index)?)?);
            }
            let mut rows = Vec::new();
            rows.try_reserve_exact(range.len()).map_err(|_| {
                Exception::throw_range(ctx, "the virtual list row table could not be allocated")
            })?;
            let mut unique = HashSet::new();
            for (index, root) in range.zip(roots) {
                let key: String = key_handler.call((index,))?;
                if !unique.insert(key.clone()) {
                    return Err(Exception::throw_type(
                        ctx,
                        &format!("virtual list get_key returned duplicate key `{key}` in one visible range"),
                    ));
                }
                rows.push((root, key));
            }
            Ok(rows)
        });
        let arena = temporary.finish();

        match described {
            Ok(rows) => Some(ItemSpecs { arena, rows }),
            Err(error) => {
                tracing::error!("error in virtual list item renderer: {error}");
                None
            }
        }
    }

    /// Cache a successful null as empty chrome, but never cache a missing or
    /// failing handler (outer None). The arena lives as long as the cached root.
    pub(crate) fn describe_dock_chrome(
        self: &Rc<Self>,
        id: CallbackId,
        payload: &serde_json::Value,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(SpecArena, Option<SpecId>)> {
        self.metrics.time_frame_script(|| {
            let call = self.layout_callback(id, window, cx).ok()?;
            let temporary = TemporarySpecArena::enter(self);
            let described = call.render_element(JsonPayload(payload));
            let arena = temporary.finish();

            match described {
                Ok(root) => Some((arena, root)),
                Err(error) => {
                    tracing::error!("error in a dock chrome handler: {error}");
                    None
                }
            }
        })
    }

    /// Renders once, and on a "not a function" failure renders again with the
    /// diagnostic prototype installed so the error can name the method and
    /// suggest a correction. See the prelude for why this is two passes.
    fn call_render(&self, object: &ViewObject, generation: u64) -> Result<SpecId> {
        match self.call_render_once(object, generation) {
            Ok(id) => Ok(id),
            Err(error) if error.to_string().contains("not a function") => {
                self.set_diagnostics(true);
                self.arena.borrow_mut().reset();
                // The first attempt already recorded handlers into the open
                // generation; the retry describes the same tree again, so it
                // must start from an empty index space.
                self.callbacks.borrow_mut().rollback();
                let diagnosed = self.call_render_once(object, generation);
                self.set_diagnostics(false);
                diagnosed
            }
            Err(error) => Err(error),
        }
    }

    fn set_diagnostics(&self, enabled: bool) {
        let _ = self.with_js(|ctx| ctx.globals().set("__diagnostics", enabled));
    }

    fn call_render_once(&self, object: &ViewObject, generation: u64) -> Result<SpecId> {
        self.with_js(|ctx| {
            let prepare_theme: Function = ctx.globals().get("__prepare_theme")?;
            prepare_theme.call::<_, ()>(())?;
            let instance = object.value.clone().restore(ctx)?;
            let render: Function = instance.get("render").map_err(|_| {
                Exception::throw_message(ctx, "view class has no render(cx) method")
            })?;
            let produced: Value = render.call((
                This(instance),
                context_object(ctx, ContextBinding::Call(generation))?,
            ))?;
            element_id(ctx, &produced)
        })
    }
}
