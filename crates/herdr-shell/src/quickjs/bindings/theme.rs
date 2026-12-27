//! JavaScript access to GPUI's current semantic theme.
use crate::runtime::{
    scope::{self, ScopePhase},
    theme_tokens::{self, ScriptTheme},
};
use rquickjs::{Ctx, Exception, Object, Result as JsResult, Value, function::Func};

pub fn install(ctx: &Ctx<'_>, module: &Object<'_>) -> JsResult<()> {
    ctx.globals()
        .set("__theme_revision", Func::from(theme_tokens::revision))?;
    ctx.globals()
        .set("__theme_snapshot", Func::from(theme_tokens::snapshot_json))?;
    module.set("set_theme", Func::from(set_theme))?;
    Ok(())
}

fn set_theme<'js>(ctx: Ctx<'js>, value: Value<'js>) -> JsResult<()> {
    if matches!(
        scope::current_phase(),
        Some(ScopePhase::Render | ScopePhase::Layout)
    ) {
        return Err(Exception::throw_type(
            &ctx,
            "set_theme(theme) cannot run during render or layout; switch themes from an event handler or task",
        ));
    }
    let source = ctx
        .json_stringify(value)?
        .ok_or_else(|| Exception::throw_type(&ctx, "set_theme(theme) expects an object"))?;
    let source = source.to_string()?;
    let supplied: ScriptTheme = serde_json::from_str(&source).map_err(|error| {
        Exception::throw_type(&ctx, &format!("invalid theme snapshot: {error}"))
    })?;
    scope::with_current_app(|cx| supplied.apply(cx))
        .ok_or_else(|| {
            Exception::throw_type(
                &ctx,
                "set_theme(theme) needs a live host call; call it from an event handler",
            )
        })?
        .map_err(|why| Exception::throw_type(&ctx, &why))?;
    ctx.globals().set("__theme_dirty", true)
}
