//! Finalize the global object after all host bindings, before any mod code.
#[cfg(test)]
mod tests;

use rquickjs::{Ctx, Exception, Result as JsResult, function::Func};

pub(super) fn install(ctx: &Ctx<'_>) -> JsResult<()> {
    install_absent_globals(ctx)?;
    // The host still needs QuickJS's Eval intrinsic to install its own prelude.
    ctx.eval(include_str!("../../prelude/sandbox.js"))
}

// Keep DOM globals absent so environment detection still sees a non-browser.
const ABSENT_GLOBALS: &[(&str, &str)] = &[
    ("setTimeout", "use cx.timer.after(ms, callback)"),
    ("setInterval", "use cx.timer.every(ms, callback)"),
    (
        "clearTimeout",
        "cancel the handle returned by cx.timer.after",
    ),
    (
        "clearInterval",
        "cancel the handle returned by cx.timer.every",
    ),
    ("require", "this runtime uses ES modules; use `import`"),
];

fn install_absent_globals(ctx: &Ctx<'_>) -> JsResult<()> {
    let globals = ctx.globals();
    for (name, hint) in ABSENT_GLOBALS {
        if globals.contains_key(*name)? {
            continue;
        }

        let message = format!("`{name}` is not available in the shell: {hint}");
        globals.set(
            *name,
            Func::from(move |ctx: Ctx<'_>| -> JsResult<()> {
                Err(Exception::throw_type(&ctx, &message))
            }),
        )?;
    }
    Ok(())
}
