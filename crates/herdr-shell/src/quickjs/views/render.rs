use crate::quickjs::bindings::dock;
use crate::quickjs::elements::element_id;
use crate::quickjs::elements::recording::TemporarySpecArena;
use crate::quickjs::execution::context::{ContextBinding, context_object};
use crate::quickjs::execution::events::RenderCall;
use crate::quickjs::execution::tasks;
use crate::quickjs::{ShellRuntime, ViewObject};
use crate::runtime::scope;
use crate::runtime::scope::ScopePhase;
use crate::view::ScriptView;
use crate::view::snapshot::RenderSnapshot;
use crate::view::spec::{CallbackId, SpecArena, SpecId};
use anyhow::Result;
use gpui::{App, Entity, Window};
use rquickjs::function::This;
use rquickjs::{Exception, Function, Object, Value};
use smallvec::SmallVec;
use std::collections::HashSet;
use std::rc::Rc;

impl ShellRuntime {
    /// Runs the script's `render` and freezes what it described.
    ///
    /// This is the only path into the VM's render function, and it is called
    /// only when a view says its description may be out of date — never once
    /// per frame. Everything it produces belongs to the returned snapshot:
    /// the element descriptions, the root, and the handlers registered while
    /// building it.
    ///
    /// The build is transactional. The scratch arena and an open callback
    /// generation are staging; they are published together at the end, and a
    /// script that throws discards both, leaving whatever snapshot the caller
    /// already had untouched.
    pub(crate) fn build_snapshot(
        self: &Rc<Self>,
        object: &ViewObject,
        view: Option<Entity<ScriptView>>,
        policy: Rc<crate::host::policy::Policy>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<RenderSnapshot> {
        // One theme sync per description makes cx.theme() a JS-only cache read.
        // The native snapshot crosses the boundary only when this revision
        // changes, rather than once per component asking for the theme.
        crate::materialize::theme_tokens::sync(cx);
        self.arena.borrow_mut().reset();
        let callbacks = self.callbacks.borrow_mut().begin();

        let first_render = !object.jit_warm.get();
        let render = || {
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
                (self.call_render(object, generation), policy)
            })
        };
        let (root, policy) = if first_render {
            self.with_jit_suspended(|| Ok(render()))?
        } else {
            render()
        };

        let root = match root {
            Ok(root) => {
                object.jit_warm.set(true);
                root
            }
            Err(error) => {
                self.callbacks.borrow_mut().abort();
                self.arena.borrow_mut().reset();
                if let Some(view) = view {
                    tasks::drain_after_render(self, view, policy, window, cx);
                }
                return Err(error);
            }
        };

        self.callbacks.borrow_mut().commit();
        // Taking the arena publishes the description and leaves a fresh scratch
        // arena behind, so the snapshot owns its nodes outright rather than
        // sharing them with the next build.
        let arena = std::mem::take(&mut *self.arena.borrow_mut());
        let snapshot = RenderSnapshot::new(
            self,
            callbacks,
            root,
            arena,
            object.application_generation(),
            view.as_ref().map(Entity::downgrade),
        );

        // Promise callbacks only run when the host drains QuickJS's job queue.
        // That drain is deferred to the event loop rather than run here: a
        // continuation is application code of unbounded length, and a render is
        // the last path it belongs on. It costs one check when nothing is
        // queued, which is the usual case.
        if let Some(view) = view {
            tasks::drain_after_render(self, view, policy, window, cx);
        }

        Ok(snapshot)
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
    ) -> Option<crate::view::spec::ItemSpecs> {
        let key_entry = self.callbacks.borrow().get(get_key)?;
        let RenderCall {
            entry,
            generation,
            _guard,
        } = self
            .enter_callback(id, ScopePhase::Layout, window, cx)
            .ok()?;
        let temporary = TemporarySpecArena::enter(self);

        let described = self.with_js(|ctx| {
            let handler = entry.value.clone().restore(ctx)?;
            let key_handler = key_entry.value.clone().restore(ctx)?;
            let payload = Object::new(ctx.clone())?;
            payload.set("start", range.start)?;
            payload.set("end", range.end)?;
            let produced: Value =
                handler.call((payload, context_object(ctx, ContextBinding::Call(generation))?))?;
            let items = produced.into_array().ok_or_else(|| {
                Exception::throw_type(
                    ctx,
                    "a virtual list's item renderer must return an array of elements, one per item in the range it was given",
                )
            })?;
            let mut roots = SmallVec::new();
            for item in items.iter::<Value>() {
                roots.push(element_id(ctx, &item?)?);
            }
            let mut keys = Vec::new();
            keys.try_reserve_exact(range.len()).map_err(|_| {
                Exception::throw_range(ctx, "the virtual list item-key table could not be allocated")
            })?;
            let mut unique = HashSet::new();
            for index in range.clone() {
                let key: String = key_handler.call((index,))?;
                if !unique.insert(key.clone()) {
                    return Err(Exception::throw_type(
                        ctx,
                        &format!("virtual list get_key returned duplicate key `{key}` in one visible range"),
                    ));
                }
                keys.push(key);
            }
            Ok((roots, keys))
        });
        let arena = temporary.finish();

        match described {
            Ok((roots, keys)) => Some(crate::view::spec::ItemSpecs::new(arena, roots, keys)),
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
            let RenderCall {
                entry,
                generation,
                _guard,
            } = self
                .enter_callback(id, ScopePhase::Layout, window, cx)
                .ok()?;
            let temporary = TemporarySpecArena::enter(self);

            let described = self.with_js(|ctx| {
                let handler = entry.value.clone().restore(ctx)?;
                let produced: Value = handler.call((
                    dock::to_js(ctx, payload)?,
                    context_object(ctx, ContextBinding::Call(generation))?,
                ))?;
                if produced.is_null() || produced.is_undefined() {
                    return Ok(None);
                }
                element_id(ctx, &produced).map(Some)
            });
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
                match diagnosed {
                    Ok(id) => Ok(id),
                    Err(better) => Err(better),
                }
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
