//! A rendered handler is owned by a snapshot. A subscription belongs to a
//! retained entity, so only its application and captured grant control it.
use crate::quickjs::ShellRuntime;
use crate::quickjs::execution::context::{ContextBinding, context_object};
use crate::quickjs::execution::tasks;
use crate::{
    host::policy::Policy,
    runtime::ApplicationGeneration,
    runtime::scope::{self, ScopePhase},
    view::ScriptView,
    view::spec::CallbackId,
};
use anyhow::{Result, anyhow};
use gpui::{App, WeakEntity, Window};
use rquickjs::{Ctx, Function, Object, Persistent, Result as JsResult};
use std::rc::Rc;

type Handler = Persistent<Function<'static>>;

pub(in crate::quickjs) struct SubscriptionHandler {
    handler: Handler,
    policy: Rc<Policy>,
    application: Option<Rc<ApplicationGeneration>>,
    view: Option<WeakEntity<ScriptView>>,
}

impl SubscriptionHandler {
    pub(in crate::quickjs) fn capture(handler: Handler) -> Self {
        Self {
            handler,
            policy: scope::policy(),
            application: scope::current_application_generation(),
            view: scope::current_view().map(|view| view.downgrade()),
        }
    }
}

/// The scope belongs to the whole dispatch. Keep it through the event's job
/// drain or through layout materialization, even after the JS call returns.
#[must_use = "keep the callback's owner and permissions active through layout"]
pub(crate) struct Callback<'a> {
    pub(in crate::quickjs) runtime: &'a Rc<ShellRuntime>,
    handler: Handler,
    generation: u64,
    _guard: scope::CallScopeGuard,
}

impl Callback<'_> {
    pub(in crate::quickjs) fn invoke<T>(
        &self,
        call: impl for<'js> FnOnce(&Ctx<'js>, Function<'js>, Object<'js>) -> JsResult<T>,
    ) -> Result<T> {
        self.runtime.with_js(|ctx| {
            let handler = self.handler.clone().restore(ctx)?;
            let context = context_object(ctx, ContextBinding::Call(self.generation))?;
            call(ctx, handler, context)
        })
    }

    fn event(
        self,
        what: &str,
        window: &mut Window,
        cx: &mut App,
        call: impl for<'js> FnOnce(&Ctx<'js>, Function<'js>, Object<'js>) -> JsResult<()>,
    ) {
        if let Err(error) = self.invoke(call) {
            tracing::error!("error in {what} handler: {error}");
        }
        tasks::drain_runtime_jobs(self.runtime, window, cx);
    }
}

impl ShellRuntime {
    pub(crate) fn layout_callback(
        self: &Rc<Self>,
        id: CallbackId,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Callback<'_>> {
        self.enter_callback(id, ScopePhase::Layout, window, cx)
    }

    fn enter_callback(
        self: &Rc<Self>,
        id: CallbackId,
        phase: ScopePhase,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Callback<'_>> {
        let entry = self
            .callbacks
            .borrow()
            .get(id)
            .ok_or_else(|| anyhow!("component callback {id} belongs to a superseded render"))?;
        anyhow::ensure!(
            entry.application.as_ref().is_none_or(|app| app.is_active()),
            "component callback {id} belongs to a retired application"
        );
        let view = entry
            .live_view()
            .ok_or_else(|| anyhow!("component callback {id} owner has been released"))?;
        let policy = view
            .as_ref()
            .map(|view| view.read(cx).policy())
            .unwrap_or_else(crate::host::policy::default);
        let (_guard, generation) =
            scope::enter_with_application(self, window, cx, phase, view, policy, entry.application);
        // A renderer may close over its registering render's cx. Ordinary events
        // get a new context and must reject a retained render context.
        if phase == ScopePhase::Layout {
            scope::adopt(entry.registered_in);
        }
        Ok(Callback {
            runtime: self,
            handler: entry.value,
            generation,
            _guard,
        })
    }

    pub(in crate::quickjs) fn dispatch_event(
        self: &Rc<Self>,
        id: CallbackId,
        what: &str,
        window: &mut Window,
        cx: &mut App,
        call: impl for<'js> FnOnce(&Ctx<'js>, Function<'js>, Object<'js>) -> JsResult<()>,
    ) {
        match self.enter_callback(id, ScopePhase::Event, window, cx) {
            Ok(callback) => callback.event(what, window, cx, call),
            Err(error) => tracing::debug!("ignored {what} event: {error}"),
        }
    }

    pub(super) fn dispatch_subscription(
        self: &Rc<Self>,
        subscription: &SubscriptionHandler,
        what: &str,
        window: &mut Window,
        cx: &mut App,
        call: impl for<'js> FnOnce(&Ctx<'js>, Function<'js>, Object<'js>) -> JsResult<()>,
    ) {
        if subscription
            .application
            .as_ref()
            .is_some_and(|app| !app.is_active())
        {
            tracing::debug!("{what} callback belongs to a retired application");
            return;
        }
        // A retained input can outlive its view. It still delivers events under
        // its original policy, with no view for notify() to invalidate.
        let view = subscription.view.as_ref().and_then(WeakEntity::upgrade);
        let (_guard, generation) = scope::enter_with_application(
            self,
            window,
            cx,
            ScopePhase::Event,
            view,
            subscription.policy.clone(),
            subscription.application.clone(),
        );
        Callback {
            runtime: self,
            handler: subscription.handler.clone(),
            generation,
            _guard,
        }
        .event(what, window, cx, call);
    }
}
