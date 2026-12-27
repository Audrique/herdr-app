//! Both globalThis.process and the bare module use the caller's grants.
use crate::quickjs::execution::values::ArrayArg;
use crate::runtime::scope;
use crate::{host::capability::CapabilityError, quickjs::execution::tasks};
use rquickjs::{
    Ctx, Exception, Function, IntoJs, Object, Promise, Result as JsResult, Value,
    function::{Args, Func, Opt, Rest},
};

// Reject denied commands at the call site. Only the blocking wait leaves the UI thread.
fn run<'js>(ctx: Ctx<'js>, command: String, args: Opt<ArrayArg<String>>) -> JsResult<Promise<'js>> {
    if !scope::policy().capabilities().may_run(&command) {
        return Err(Exception::throw_type(
            &ctx,
            &CapabilityError::ExecuteDenied(command).to_string(),
        ));
    }

    let args = args.0.map(|ArrayArg(args)| args).unwrap_or_default();
    let cancellation = crate::host::process::Cancellation::new();
    let worker_cancellation = cancellation.clone();
    tasks::blocking_cancellable(
        &ctx,
        "process.run(command, args)",
        move || cancellation.cancel(),
        move || {
            crate::host::process::run_bounded(
                &command,
                &args,
                crate::host::process::Limits::default(),
                worker_cancellation,
            )
        },
    )
}

fn next_tick<'js>(ctx: Ctx<'js>, callback: Function<'js>, args: Rest<Value<'js>>) -> JsResult<()> {
    let mut deferred = Args::new(ctx, args.len());
    for argument in args.0 {
        deferred.push_arg(argument)?;
    }
    callback.defer_arg(deferred)
}

impl<'js> IntoJs<'js> for crate::host::process::Output {
    fn into_js(self, ctx: &Ctx<'js>) -> JsResult<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("code", self.code)?;
        object.set("stdout", self.stdout)?;
        object.set("stderr", self.stderr)?;
        Ok(object.into_value())
    }
}

pub(super) fn install(ctx: &Ctx<'_>) -> JsResult<()> {
    let process = Object::new(ctx.clone())?;

    process.set("run", Func::from(run))?;
    process.set("nextTick", Func::from(next_tick))?;

    process.set(
        "exit",
        Func::from(|ctx: Ctx<'_>, code: Opt<i32>| -> JsResult<()> {
            if !scope::policy().capabilities().may_exit() {
                return Err(Exception::throw_type(
                    &ctx,
                    "process.exit() is not granted; set capabilities.process.exit to true in the manifest",
                ));
            }

            // Only the owning host can decide whether to close a view or quit.
            let Some(handler) = crate::runtime::exit_handler() else {
                return Err(Exception::throw_message(
                    &ctx,
                    "process.exit() is granted but this host installed no handler for it; \
                     a host that grants exit has to say what exit means \
                     (herdr_shell::on_exit_request)",
                ));
            };

            let request =
                crate::runtime::ExitRequest::new(code.0.unwrap_or(0), crate::runtime::scope::current_view());
            crate::runtime::scope::with_current(|window, cx| handler(request, window, cx)).ok_or_else(|| {
                Exception::throw_type(
                    &ctx,
                    "process.exit() needs a live host call; call it from init(), an event \
                     handler or a task",
                )
            })
        }),
    )?;

    process.set("platform", std::env::consts::OS)?;
    process.set("arch", std::env::consts::ARCH)?;
    ctx.globals().set("process", process)?;
    Ok(())
}

pub(super) struct Process;
impl super::Namespace for Process {
    const NAMED: &[&str] = &["run", "exit", "nextTick", "platform", "arch"];
    fn object<'js>(ctx: &Ctx<'js>) -> JsResult<Object<'js>> {
        ctx.globals().get("process")
    }
}
