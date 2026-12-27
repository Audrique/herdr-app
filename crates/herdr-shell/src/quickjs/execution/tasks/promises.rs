use super::{Host, Readiness, Task};
use crate::runtime::scope;
use rquickjs::{
    Ctx, Exception, Function, IntoJs, Persistent, Promise, Result as JsResult, function::Func,
};
use std::{future::Future, rc::Rc, sync::mpsc, time::Duration};

/// Only the sending half crosses threads. JS values stay with the foreground task.
pub(in crate::quickjs) struct ActorCompletion<T = ()>(mpsc::Sender<Result<T, String>>);

impl<T> ActorCompletion<T> {
    pub(in crate::quickjs) fn settle(self, outcome: Result<T, String>) {
        let _ = self.0.send(outcome);
    }
}

impl Host {
    pub(in crate::quickjs) fn deferred<'js>(
        &self,
        ctx: &Ctx<'js>,
        api: &'static str,
        resolve: Function<'js>,
        reject: Function<'js>,
    ) -> JsResult<impl FnOnce(Result<(), String>) + use<>> {
        let pending = PendingPromise::register(self.clone(), ctx, api, resolve, reject)?;
        Ok(move |outcome| pending.settle(outcome))
    }
}

struct PendingPromise {
    host: Host,
    task: Rc<Task>,
}

impl PendingPromise {
    fn new<'js>(ctx: &Ctx<'js>, api: &'static str) -> JsResult<(Promise<'js>, Self)> {
        let (promise, resolve, reject) = ctx.promise()?;
        Ok((
            promise,
            Self::register(Host::capture(ctx, api)?, ctx, api, resolve, reject)?,
        ))
    }

    fn register<'js>(
        host: Host,
        ctx: &Ctx<'js>,
        api: &'static str,
        resolve: Function<'js>,
        reject: Function<'js>,
    ) -> JsResult<Self> {
        let task = Task::for_call(
            ctx,
            api,
            scope::current_view().map(|view| view.downgrade()),
            Some(Persistent::save(ctx, resolve)),
        )?;
        task.rejection.replace(Some(Persistent::save(ctx, reject)));
        task.start(ctx)?;
        Ok(Self { host, task })
    }

    fn settle<T: for<'a> IntoJs<'a>>(self, outcome: Result<T, String>) {
        let Self { task, host } = self;
        if let Readiness::Ready(owner) = task.readiness() {
            let resolve = task.take_callback();
            let reject = task.take_rejection();

            host.resume(&task, owner, move |ctx| {
                settle_awaited(ctx, resolve, reject, outcome)
            });
        }
        task.finish();
    }

    fn run_blocking<T: for<'a> IntoJs<'a> + Send + 'static>(
        self,
        work: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) {
        self.host
            .clone()
            .run_blocking(work, move |outcome| self.settle(outcome));
    }
}

/// Keep actor receivers off the background worker pool so a read cannot starve a write.
pub(in crate::quickjs) fn actor_promise<'js, T>(
    ctx: &Ctx<'js>,
    api: &'static str,
) -> JsResult<(Promise<'js>, ActorCompletion<T>)>
where
    T: for<'a> IntoJs<'a> + Send + 'static,
{
    let (promise, pending) = PendingPromise::new(ctx, api)?;
    // A socket thread must never wake a GPUI local task directly. Poll the
    // reply from the foreground clock without occupying a background worker.
    let (completion, receiver) = mpsc::channel();
    let foreground = pending.host.foreground.clone();
    let clock = foreground.scheduler_executor();
    foreground
        .spawn(async move {
            loop {
                match receiver.try_recv() {
                    Ok(outcome) => return pending.settle(outcome),
                    Err(mpsc::TryRecvError::Disconnected) => {
                        return pending.settle::<T>(Err(
                            "actor stopped before completing the operation".into(),
                        ));
                    }
                    Err(mpsc::TryRecvError::Empty)
                        if matches!(pending.task.readiness(), Readiness::Ready(_)) =>
                    {
                        clock.timer(Duration::from_millis(10)).await;
                    }
                    Err(mpsc::TryRecvError::Empty) => return pending.task.finish(),
                }
            }
        })
        .detach();
    Ok((promise, ActorCompletion(completion)))
}

pub(in crate::quickjs) fn awaiting<'js, T>(
    ctx: &Ctx<'js>,
    api: &'static str,
    work: impl Future<Output = Result<T, String>> + Send + 'static,
) -> JsResult<Promise<'js>>
where
    T: for<'a> IntoJs<'a> + Send + 'static,
{
    let (promise, pending) = PendingPromise::new(ctx, api)?;
    let work = pending.task.until_cancelled(work);

    if let Some(runtime) = pending.task.closing_runtime() {
        let (sender, receiver) = mpsc::channel();
        let task = pending.task;
        std::thread::spawn(move || {
            let _ = sender.send(smol::block_on(work));
        });

        runtime.tasks.on_poll(move |runtime| {
            let outcome = match receiver.try_recv() {
                Ok(Some(outcome)) => outcome,
                Err(mpsc::TryRecvError::Empty) => return false,
                _ => {
                    task.finish();
                    return true;
                }
            };
            if matches!(task.readiness(), Readiness::Ready(_)) {
                let resolve = task.take_callback();
                let reject = task.take_rejection();
                let result = runtime.with_js(|ctx| settle_awaited(ctx, resolve, reject, outcome));
                if let Err(error) = result {
                    tracing::warn!("error settling View.close host call: {error}");
                }
            }
            task.finish();
            true
        });
        return Ok(promise);
    }

    pending
        .host
        .foreground
        .clone()
        .spawn(async move {
            match pending.host.background.spawn(work).await {
                Some(outcome) => pending.settle(outcome),
                None => pending.task.finish(),
            }
        })
        .detach();

    Ok(promise)
}

/// Adds explicit cancellation without changing owning-view cancellation.
pub(in crate::quickjs) fn awaiting_cancellable<'js, T>(
    ctx: &Ctx<'js>,
    api: &'static str,
    work: impl Future<Output = Result<T, String>> + Send + 'static,
    cancellation_value: Option<T>,
) -> JsResult<Promise<'js>>
where
    T: for<'a> IntoJs<'a> + Send + 'static,
{
    let Some(value) = cancellation_value else {
        return awaiting(ctx, api, work);
    };
    let (stop, stopped) = async_channel::bounded::<()>(1);
    let promise = awaiting(
        ctx,
        api,
        smol::future::or(
            async move {
                let _ = stopped.recv().await;
                Ok(value)
            },
            work,
        ),
    )?;
    promise.as_object().expect("a promise is an object").set(
        "cancel",
        Func::from(move || {
            let _ = stop.try_send(());
        }),
    )?;
    Ok(promise)
}

fn settle_awaited<'js, T: IntoJs<'js>>(
    ctx: &Ctx<'js>,
    resolve: Option<Persistent<Function<'static>>>,
    reject: Option<Persistent<Function<'static>>>,
    outcome: Result<T, String>,
) -> JsResult<()> {
    match outcome {
        Ok(value) => match resolve {
            Some(resolve) => resolve.restore(ctx)?.call::<_, ()>((value,)),
            None => Ok(()),
        },
        Err(message) => match reject {
            Some(reject) => reject
                .restore(ctx)?
                .call::<_, ()>((Exception::from_message(ctx.clone(), &message)?,)),
            None => Ok(()),
        },
    }
}

/// Check capabilities synchronously before dispatching blocking host I/O.
pub(in crate::quickjs) fn blocking<'js, T>(
    ctx: &Ctx<'js>,
    api: &'static str,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> JsResult<Promise<'js>>
where
    T: for<'a> IntoJs<'a> + Send + 'static,
{
    let (promise, pending) = PendingPromise::new(ctx, api)?;
    pending.run_blocking(work);
    Ok(promise)
}

/// [`blocking`] with a hook that interrupts the underlying host operation.
pub(in crate::quickjs) fn blocking_cancellable<'js, T>(
    ctx: &Ctx<'js>,
    api: &'static str,
    interrupt: impl FnOnce() + 'static,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> JsResult<Promise<'js>>
where
    T: for<'a> IntoJs<'a> + Send + 'static,
{
    let (promise, pending) = PendingPromise::new(ctx, api)?;
    pending.task.cancellation.replace(Some(Box::new(interrupt)));
    let watching = pending.task.clone();
    let background = pending.host.background.clone();
    pending
        .host
        .foreground
        .spawn(async move {
            loop {
                background.timer(Duration::from_millis(25)).await;
                match watching.readiness() {
                    Readiness::Ready(_) => {}
                    Readiness::OwnerGone => {
                        watching.cancel();
                        break;
                    }
                    Readiness::Cancelled => break,
                }
            }
        })
        .detach();
    pending.run_blocking(work);
    Ok(promise)
}
