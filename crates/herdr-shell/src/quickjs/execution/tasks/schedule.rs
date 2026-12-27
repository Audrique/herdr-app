use super::{Host, Readiness, Task};
use crate::{
    quickjs::execution::{
        context::context_object,
        errors::{describe, describe_rejection},
    },
    runtime::scope,
    view::ScriptView,
};
use gpui::{Entity, WeakEntity};
use rquickjs::{
    Ctx, Exception, FromJs, Function, Object, Persistent, Promise, Result as JsResult, Value,
    function::{Func, Opt, This},
};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

pub(in crate::quickjs) fn install(ctx: &Ctx<'_>) -> JsResult<()> {
    let globals = ctx.globals();
    globals.set("__sleep", Func::from(js_sleep))?;
    globals.set("__spawn", Func::from(js_spawn))?;
    globals.set("__timer_after", Func::from(js_timer_after))?;
    globals.set("__timer_every", Func::from(js_timer_every))?;

    Ok(())
}

fn js_sleep<'js>(ctx: Ctx<'js>, ms: Opt<f64>) -> JsResult<Promise<'js>> {
    const API: &str = "cx.sleep(ms)";

    let delay = duration(&ctx, API, ms.0.unwrap_or_default())?;
    let host = Host::capture(&ctx, API)?;
    let (promise, resolve, _reject) = ctx.promise()?;

    let task = Task::for_call(
        &ctx,
        API,
        scope::current_view().map(|view| view.downgrade()),
        Some(Persistent::save(&ctx, resolve)),
    )?;
    task.start(&ctx)?;

    if let Some(runtime) = task.closing_runtime() {
        let due = Instant::now() + delay;
        runtime.tasks.on_poll(move |runtime| {
            if Instant::now() < due {
                return false;
            }
            if matches!(task.readiness(), Readiness::Ready(_))
                && let Some(resolve) = task.take_callback()
                && let Err(error) = runtime.with_js(|ctx| resolve.restore(ctx)?.call::<_, ()>(()))
            {
                tracing::warn!("error settling View.close sleep: {error}");
            }
            task.finish();
            true
        });
        return Ok(promise);
    }

    task.run_timer(host, delay, Timer::Sleep);
    Ok(promise)
}

fn js_spawn<'js>(
    ctx: Ctx<'js>,
    body: Function<'js>,
    opts: Opt<Value<'js>>,
) -> JsResult<Object<'js>> {
    let task = Task::for_call(
        &ctx,
        "cx.spawn(fn)",
        owner_from_options(&ctx, opts.0.as_ref())?,
        None,
    )?;
    let context = context_object(&ctx, task.binding())?;
    let handle = task.start_with_handle(&ctx)?;
    let pending = match body.call::<_, Value>((context,)) {
        Ok(value) => value.into_promise(),
        Err(error) => {
            tracing::error!("error in gpui.spawn: {}", describe(&ctx, error));
            None
        }
    };
    if let Some(promise) = pending {
        // Looking up or invoking 'then' can run user code and throw before
        // either completion callback is installed.
        adopt(&promise, &task).inspect_err(|_| task.finish())?;
    } else {
        task.finish();
    }
    Ok(handle)
}

fn js_timer_after<'js>(
    ctx: Ctx<'js>,
    ms: f64,
    handler: Function<'js>,
    opts: Opt<Value<'js>>,
) -> JsResult<Object<'js>> {
    schedule(
        ctx,
        "cx.timer.after(ms, fn)",
        ms,
        handler,
        opts,
        Timer::After,
    )
}

// Measure the interval from the end of each callback to avoid stacking ticks.
fn js_timer_every<'js>(
    ctx: Ctx<'js>,
    ms: f64,
    handler: Function<'js>,
    opts: Opt<Value<'js>>,
) -> JsResult<Object<'js>> {
    schedule(
        ctx,
        "cx.timer.every(ms, fn)",
        ms,
        handler,
        opts,
        Timer::Every,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Timer {
    Sleep,
    After,
    Every,
}

fn schedule<'js>(
    ctx: Ctx<'js>,
    api: &'static str,
    ms: f64,
    handler: Function<'js>,
    opts: Opt<Value<'js>>,
    timer: Timer,
) -> JsResult<Object<'js>> {
    let delay = duration(&ctx, api, ms)?;
    let host = Host::capture(&ctx, api)?;

    let task = Task::for_call(
        &ctx,
        api,
        owner_from_options(&ctx, opts.0.as_ref())?,
        Some(Persistent::save(&ctx, handler)),
    )?;
    let handle = task.start_with_handle(&ctx)?;
    task.run_timer(host, delay, timer);
    Ok(handle)
}

impl Task {
    fn run_timer(self: &Rc<Self>, host: Host, delay: Duration, timer: Timer) {
        let task = self.clone();
        let foreground = host.foreground.clone();
        foreground
            .spawn(self.until_cancelled(async move {
                loop {
                    host.background.timer(delay).await;
                    let Readiness::Ready(owner) = task.readiness() else {
                        break;
                    };
                    let callback = match timer {
                        Timer::Every => task.clone_callback(),
                        Timer::After | Timer::Sleep => task.take_callback(),
                    };
                    let Some(callback) = callback else {
                        break;
                    };
                    host.resume(&task, owner, |ctx| {
                        let callback = callback.restore(ctx)?;
                        match timer {
                            Timer::Sleep => callback.call(()),
                            Timer::After | Timer::Every => {
                                callback.call((context_object(ctx, task.binding())?,))
                            }
                        }
                    });
                    if timer != Timer::Every || task.is_done() {
                        break;
                    }
                }
                task.finish();
            }))
            .detach();
    }

    fn start_with_handle<'js>(self: &Rc<Self>, ctx: &Ctx<'js>) -> JsResult<Object<'js>> {
        let cancel = Rc::downgrade(self);
        let status = cancel.clone();
        let handle = Object::new(ctx.clone())?;
        handle.set(
            "cancel",
            Func::from(move || {
                if let Some(task) = cancel.upgrade() {
                    task.cancel();
                }
            }),
        )?;
        handle.set(
            "is_done",
            Func::from(move || status.upgrade().is_none_or(|task| task.is_done())),
        )?;
        self.start(ctx)?;
        Ok(handle)
    }
}

fn adopt<'js>(promise: &Promise<'js>, task: &Rc<Task>) -> JsResult<()> {
    let settled = task.clone();
    let failed = task.clone();

    promise.then()?.call::<_, ()>((
        This(promise.clone()),
        Func::from(move || settled.finish()),
        Func::from(move |failure: ScriptFailure| {
            if !failed.is_done() {
                tracing::error!("unhandled rejection in gpui.spawn: {}", failure.0);
            }
            failed.finish();
        }),
    ))
}

struct ScriptFailure(String);

impl<'js> FromJs<'js> for ScriptFailure {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        Ok(Self(describe_rejection(ctx, &value)))
    }
}

/// An explicit null owner detaches from the view. No task may claim another view.
fn owner_from_options<'js>(
    ctx: &Ctx<'js>,
    opts: Option<&Value<'js>>,
) -> JsResult<Option<WeakEntity<ScriptView>>> {
    let current = scope::current_view();
    let default = || Ok(current.as_ref().map(Entity::downgrade));

    let Some(options) = opts.and_then(Value::as_object) else {
        return default();
    };
    let owner: Value = options.get("owner")?;
    if owner.is_undefined() {
        return default();
    }
    if owner.is_null() {
        return Ok(None);
    }

    let Some(owner) = owner.as_object() else {
        return Err(Exception::throw_type(
            ctx,
            "opts.owner must be a view instance, or null for a task that outlives every view",
        ));
    };

    let is_current = current
        .as_ref()
        .and_then(|view| scope::with_current_app(|app| view.read(app).object().clone()))
        .and_then(|object| object.restore(ctx).ok())
        .is_some_and(|object| &object == owner);
    // A reload runs the new build's `init` while the view still holds the old
    // instance (it is swapped in only once init succeeds), so the instance
    // being initialised is the running view too.
    let is_initializing = current.is_some()
        && scope::current_runtime().is_some_and(|runtime| runtime.is_initializing(ctx, owner));

    if is_current || is_initializing {
        default()
    } else {
        Err(Exception::throw_type(
            ctx,
            "opts.owner must be the view that is running, or null; a task cannot yet be owned \
             by another view",
        ))
    }
}

fn duration(ctx: &Ctx<'_>, api: &str, ms: f64) -> JsResult<Duration> {
    if !ms.is_finite() || ms < 0.0 {
        return Err(Exception::throw_type(
            ctx,
            &format!("{api} expects a non-negative number of milliseconds, got {ms}"),
        ));
    }
    Duration::try_from_secs_f64(ms / 1000.0)
        .ok()
        .filter(|delay| Instant::now().checked_add(*delay).is_some())
        .ok_or_else(|| {
            Exception::throw_range(
                ctx,
                &format!("{api} milliseconds are outside the supported duration range"),
            )
        })
}
