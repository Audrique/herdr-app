pub(in crate::quickjs) mod handles;

pub(in crate::quickjs) mod cleanup;
pub(in crate::quickjs) mod dock;
pub(in crate::quickjs) mod lifecycle;
pub(in crate::quickjs) mod nested;
mod owner;
pub(in crate::quickjs) mod panels;
pub(in crate::quickjs) mod render;
use crate::quickjs::{ShellRuntime, ViewObject, ViewStateCheckpoint, ViewType};
use crate::runtime::scope;
use crate::runtime::scope::ScopePhase;
use crate::view::ScriptView;
use anyhow::Result;
use gpui::{App, AppContext as _, Entity, Window};
use rquickjs::function::This;
use rquickjs::{
    Ctx, Error as JsError, Exception, Function, Object, Persistent, Result as JsResult, Value,
};
use std::cell::Cell;
use std::rc::Rc;

pub(in crate::quickjs) fn refuse_nested_view_mutation(
    ctx: &Ctx<'_>,
    api: &str,
    action: &str,
) -> JsResult<()> {
    let Some(phase @ (ScopePhase::Render | ScopePhase::Layout)) = scope::current_phase() else {
        return Ok(());
    };
    Err(Exception::throw_type(
        ctx,
        &format!(
            "{api} cannot run during {}; {action} retained views from init(), an event handler \
             or a task",
            phase.as_str()
        ),
    ))
}

pub(in crate::quickjs) fn nested_view_needs_call(ctx: &Ctx<'_>, api: &str) -> JsError {
    Exception::throw_type(
        ctx,
        &format!("{api} needs a live host call; use it from init(), an event handler or a task"),
    )
}

impl ShellRuntime {
    /// Constructs one instance of a view class.
    ///
    /// `init` is where a view creates the state it keeps across frames, and
    /// creating an entity needs a `Window` and an `App`. So construction opens
    /// a scope of its own rather than running in the gap between host calls.
    #[cfg(test)]
    pub(crate) fn instantiate(
        self: &Rc<Self>,
        view_type: &ViewType,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<ViewObject> {
        let application = view_type.application.clone();
        let (_guard, _generation) = scope::enter_with_application(
            self,
            window,
            cx,
            ScopePhase::Event,
            None,
            crate::host::policy::default(),
            application.clone(),
        );
        let instance = match self.construct(view_type) {
            Ok(instance) => instance,
            Err(error) => {
                if let Some(application) = application {
                    self.release_application_generation(&application, cx);
                }
                return Err(error);
            }
        };
        if let Err(error) = self.initialize(&instance, None) {
            if let Some(application) = application {
                self.release_application_generation(&application, cx);
            }
            return Err(error);
        }
        Ok(instance)
    }

    /// Constructs and initializes a script view under its final owner.
    ///
    /// `init()` may start asynchronous work. Creating the GPUI entity first is
    /// what gives those tasks an owner, so a later `cx.notify()` can invalidate
    /// this view and dropping the view can cancel its work.
    #[cfg(test)]
    pub(crate) fn instantiate_view(
        self: &Rc<Self>,
        view_type: &ViewType,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<ScriptView>> {
        self.instantiate_view_with_policy(view_type, crate::host::policy::default(), window, cx)
    }

    pub(crate) fn instantiate_view_with_policy(
        self: &Rc<Self>,
        view_type: &ViewType,
        policy: Rc<crate::host::policy::Policy>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<ScriptView>> {
        let application = view_type.application.clone();
        let (construct_scope, _) = scope::enter_with_application(
            self,
            window,
            cx,
            ScopePhase::Event,
            None,
            policy.clone(),
            application.clone(),
        );
        let object = match self.construct(view_type) {
            Ok(object) => object,
            Err(error) => {
                if let Some(application) = application {
                    self.release_application_generation(&application, cx);
                }
                return Err(error);
            }
        };
        drop(construct_scope);
        let view = cx.new(|_| ScriptView::with_policy(self.clone(), object, policy.clone()));
        let object = view.read(cx).object().clone();

        let (_initialize_scope, _) = scope::enter_with_application(
            self,
            window,
            cx,
            ScopePhase::Event,
            Some(view.clone()),
            policy,
            application.clone(),
        );
        let initialized = self.initialize(&object, None);
        let nested = self.flush_pending_nested_views(window, cx);
        if let Err(error) = initialized.and(nested) {
            if let Some(application) = application {
                self.release_application_generation(&application, cx);
            }
            return Err(error);
        }
        Ok(view)
    }

    pub(crate) fn instantiate_for_view(
        self: &Rc<Self>,
        view_type: &ViewType,
        view: Entity<ScriptView>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<ViewObject> {
        let policy = view.read(cx).policy();
        let application = view_type.application.clone();
        let (_guard, _) = scope::enter_with_application(
            self,
            window,
            cx,
            ScopePhase::Event,
            Some(view),
            policy,
            application.clone(),
        );
        let object = match self.construct(view_type) {
            Ok(object) => object,
            Err(error) => {
                if let Some(application) = application {
                    self.release_application_generation(&application, cx);
                }
                return Err(error);
            }
        };
        let initialized = self.initialize(&object, None);
        let nested = self.flush_pending_nested_views(window, cx);
        if let Err(error) = initialized.and(nested) {
            if let Some(application) = application {
                self.release_application_generation(&application, cx);
            }
            return Err(error);
        }
        Ok(object)
    }

    pub(in crate::quickjs) fn construct(&self, view_type: &ViewType) -> Result<ViewObject> {
        self.with_jit_suspended(|| {
            self.with_js(|ctx| {
                let class = view_type.value.clone().restore(ctx)?;
                let construct: Function = ctx.globals().get("__construct")?;
                let instance: Object = construct.call((class,))?;
                Ok(ViewObject {
                    value: Persistent::save(ctx, instance),
                    module_lease: view_type.module_lease.clone(),
                    application: view_type.application.clone(),
                    jit_warm: Rc::new(Cell::new(false)),
                })
            })
        })
    }

    /// Captures reachable ordinary objects and callable objects without invoking getters.
    /// The returned closure restores descriptors in place only when their
    /// post-update state still permits the required redefinition/deletion,
    /// preserving object identity for callbacks and tasks that already captured
    /// the instance. Private/internal slots, non-configurable additions, and a
    /// property hardened from configurable to non-configurable cannot be
    /// restored by JavaScript reflection.
    /// The checkpoint, for a child that has script to run.
    ///
    /// `update_in_context` returns without calling anything when the instance
    /// has no `update`, so for such a child the walk journals a graph nothing
    /// is going to touch.
    pub(in crate::quickjs) fn checkpoint_view_object_if_updatable(
        &self,
        object: &ViewObject,
    ) -> Result<Option<ViewStateCheckpoint>> {
        let updatable = self.with_js(|ctx| {
            let instance = object.value.clone().restore(ctx)?;
            let update: Value = instance.get("update")?;
            Ok(!(update.is_undefined() || update.is_null()))
        })?;
        if !updatable {
            return Ok(None);
        }
        self.checkpoint_view_object(object).map(Some)
    }

    fn checkpoint_view_object(&self, object: &ViewObject) -> Result<ViewStateCheckpoint> {
        self.with_js(|ctx| {
            let instance = object.value.clone().restore(ctx)?;
            let checkpoint: Function = ctx.globals().get("__checkpoint_view")?;
            let restore: Function = checkpoint.call((instance,))?;
            Ok(ViewStateCheckpoint(Persistent::save(ctx, restore)))
        })
    }

    pub(in crate::quickjs) fn restore_view_object(
        &self,
        checkpoint: ViewStateCheckpoint,
    ) -> Result<()> {
        self.with_js(|ctx| {
            let restore = checkpoint.0.restore(ctx)?;
            restore.call::<_, ()>(())
        })
    }

    /// Whether `object` is the instance whose `init` is running now.
    pub(crate) fn is_initializing<'js>(&self, ctx: &Ctx<'js>, object: &Object<'js>) -> bool {
        self.initializing_views
            .borrow()
            .last()
            .and_then(|view| view.value.clone().restore(ctx).ok())
            .is_some_and(|value| &value == object)
    }

    pub(in crate::quickjs) fn initialize(
        &self,
        object: &ViewObject,
        initial_props: Option<Persistent<Value<'static>>>,
    ) -> Result<()> {
        self.initializing_views.borrow_mut().push(object.clone());
        let initialized = self.with_jit_suspended(|| {
            self.with_js(|ctx| {
                let instance = object.value.clone().restore(ctx)?;
                let initialize: Function = ctx.globals().get("__initialize")?;
                let props = match initial_props {
                    Some(props) => props.restore(ctx)?,
                    None => Value::new_undefined(ctx.clone()),
                };
                initialize.call::<_, ()>((instance, props))
            })
        });
        let initializing = self.initializing_views.borrow_mut().pop();
        debug_assert!(initializing.is_some());
        initialized
    }

    pub(in crate::quickjs) fn update_in_context<'js>(
        &self,
        ctx: &Ctx<'js>,
        object: &ViewObject,
        props: Value<'js>,
    ) -> JsResult<()> {
        let instance = object.value.clone().restore(ctx)?;
        let update: Value = instance.get("update")?;
        if update.is_undefined() || update.is_null() {
            return Ok(());
        }
        let update = update.as_function().ok_or_else(|| {
            Exception::throw_type(ctx, "a nested view's update property must be a function")
        })?;
        update.call::<_, ()>((This(instance), props))
    }
}
