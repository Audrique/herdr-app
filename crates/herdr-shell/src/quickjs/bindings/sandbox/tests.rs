use super::*;
use crate::quickjs::modules::standard;
use rquickjs::{Context as JsContext, Runtime as JsRuntime, Value};

fn sandboxed() -> (JsRuntime, JsContext) {
    let runtime = JsRuntime::new().unwrap();
    let context = JsContext::full(&runtime).unwrap();
    context.with(|ctx| {
        standard::install(&ctx).unwrap();
        install(&ctx).unwrap();
    });
    (runtime, context)
}

/// The message of the exception a piece of script threw, or `None` if it
/// did not throw.
fn rejection(context: &JsContext, source: &str) -> Option<String> {
    context.with(|ctx| {
        let result = ctx.eval::<Value, _>(source);
        result.err()?;
        let caught = ctx.catch();
        Some(
            caught
                .as_exception()
                .and_then(|exception| exception.message())
                .unwrap_or_else(|| format!("{caught:?}")),
        )
    })
}

#[test]
fn only_the_host_can_evaluate_source() {
    let (_runtime, context) = sandboxed();
    assert!(rejection(&context, "eval('1 + 1')").is_some());
    // The host's own evaluation path is `JS_Eval`, not the global, so
    // removing the global does not disarm the engine itself.
    let still_works: i32 = context.with(|ctx| ctx.eval("1 + 1").unwrap());
    assert_eq!(still_works, 2);
}

#[test]
fn every_function_constructor_is_closed_as_an_eval_path() {
    let (_runtime, context) = sandboxed();

    for source in [
        "new Function('return 1')()",
        "Function('return 1')()",
        "(function () {}).constructor('return 1')()",
        "(() => {}).constructor('return 1')()",
        "(async function () {}).constructor('return 1')",
        "(function* () {}).constructor('return 1')",
        "(async function* () {}).constructor('return 1')",
    ] {
        assert!(
            rejection(&context, source).is_some(),
            "`{source}` is a way back to a compiler"
        );
    }
}

#[test]
fn the_function_stub_keeps_the_ordinary_uses_of_function_working() {
    let (_runtime, context) = sandboxed();

    let intact: bool = context
        .with(|ctx| {
            ctx.eval(
                "((f) => f instanceof Function && f.call(null, 1) === 1 && \
                  typeof f.bind(null) === 'function')((x) => x)",
            )
        })
        .unwrap();
    assert!(intact);
}

#[test]
fn strict_builtins_defeat_prototype_pollution() {
    let (_runtime, context) = sandboxed();

    // Application code is module code, which is strict by definition, so a
    // write to a frozen prototype is a `TypeError` the author sees.
    assert!(rejection(&context, "Object.prototype.polluted = 1;").is_some());
    assert!(rejection(&context, "Array.prototype.first = () => 1;").is_some());

    // A sloppy-mode write discards silently instead of throwing — that is
    // ECMAScript's rule, not a hole in the policy. Assert the outcome that
    // actually matters: the property never appears.
    let leaked: bool = context
        .with(|ctx| {
            let mut options = rquickjs::context::EvalOptions::default();
            options.strict = false;
            ctx.eval_with_options(
                "Object.prototype.polluted = 1; ({}).polluted !== undefined",
                options,
            )
        })
        .unwrap();
    assert!(!leaked);
}

#[test]
fn independent_contexts_have_the_same_protections() {
    let (_first_runtime, first) = sandboxed();
    let (_second_runtime, second) = sandboxed();
    for context in [&first, &second] {
        let error = rejection(context, "new Function('return 1')").unwrap();
        assert!(
            error.contains("disabled") && !error.contains("--dev"),
            "{error}"
        );
        assert!(rejection(context, "Array.prototype.first = () => 1").is_some());
    }
}

#[test]
fn process_run_refuses_without_a_grant_and_names_the_manifest_key() {
    let (_runtime, context) = sandboxed();

    let message = rejection(&context, "process.run('git', ['status'])")
        .expect("process.run must refuse an undeclared command");
    assert!(
        message.contains("capabilities.fs.execute"),
        "the refusal must name the key to declare, got: {message}"
    );
    assert!(message.contains("git"), "and the command, got: {message}");
}

#[test]
fn filesystem_access_does_not_grant_process_exit() {
    let (_runtime, context) = sandboxed();
    let tree = crate::tests::TempTree::new("policy-fs");
    let _scope = crate::host::policy::test_scope(crate::Policy::new().with_capabilities(
        crate::host::capability::Capabilities::new().read_roots([tree.path().to_owned()]),
    ));
    crate::runtime::clear_exit_handler();

    let message = rejection(&context, "process.exit(0)")
        .expect("filesystem access must not grant process.exit");
    assert!(
        message.contains("capabilities.process.exit"),
        "the refusal must name the key to declare, got: {message}"
    );
}

#[test]
fn a_granted_exit_without_a_handler_says_so_rather_than_succeeding() {
    let (_runtime, context) = sandboxed();
    let _scope = crate::host::policy::test_scope(
        crate::Policy::new()
            .with_capabilities(crate::host::capability::Capabilities::new().exit(true)),
    );
    crate::runtime::clear_exit_handler();

    let message = rejection(&context, "process.exit(3)")
        .expect("a granted exit with no handler must not report success");
    assert!(
        message.contains("no handler"),
        "the failure must name the host's omission, got: {message}"
    );
}

#[test]
fn withheld_globals_report_what_to_use_instead() {
    let (_runtime, context) = sandboxed();

    let message = rejection(&context, "setTimeout(() => {}, 0)").unwrap();
    assert!(message.contains("cx.timer.after"), "got: {message}");
    let message = rejection(&context, "setInterval(() => {}, 0)").unwrap();
    assert!(message.contains("cx.timer.every"), "got: {message}");
    let message = rejection(&context, "clearTimeout(1)").unwrap();
    assert!(message.contains("cx.timer.after"), "got: {message}");
    let message = rejection(&context, "clearInterval(1)").unwrap();
    assert!(message.contains("cx.timer.every"), "got: {message}");

    // Environment detection has to keep working, so the DOM names stay
    // absent rather than becoming throwing stubs.
    let detected: bool = context
        .with(|ctx| ctx.eval("typeof window === 'undefined' && typeof document === 'undefined'"))
        .unwrap();
    assert!(detected);
}

#[test]
fn quickjs_libc_is_not_reachable() {
    let (_runtime, context) = sandboxed();

    // `std` and `os` are quickjs-libc, and rquickjs-sys does not compile
    // that file at all — this is a regression guard on the build, not a
    // check on anything this module removed.
    let absent: bool = context
        .with(|ctx| ctx.eval("typeof std === 'undefined' && typeof os === 'undefined'"))
        .unwrap();
    assert!(absent);

    // The resolver reports unavailable imports asynchronously.
    let deferred: bool = context
        .with(|ctx| ctx.eval("import('std') instanceof Promise"))
        .unwrap();
    assert!(deferred);
}
