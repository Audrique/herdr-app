use crate::quickjs::elements::arguments::{Argument, Arguments, ElementId};
use crate::quickjs::elements::dispatch::unknown_method;
use crate::quickjs::{ShellRuntime, upgrade};
use crate::view::spec::{SpecId, SpecOp};
use rquickjs::function::{Func, Opt};
use rquickjs::{Ctx, Exception, Object, Result as JsResult};
use std::rc::Weak;

pub(in crate::quickjs) fn install(
    globals: &Object<'_>,
    runtime: &Weak<ShellRuntime>,
) -> JsResult<()> {
    let state_runtime = runtime.clone();
    globals.set(
        "__state",
        Func::from(
            move |ctx: Ctx<'_>, ElementId(id): ElementId, name: String| -> JsResult<SpecId> {
                upgrade(&state_runtime, &ctx)?.begin_state(&ctx, id, &name)
            },
        ),
    )?;

    globals.set(
        "__unknown",
        Func::from(|ctx: Ctx<'_>, name: String| -> JsResult<()> {
            Err(Exception::throw_type(&ctx, &unknown_method(&name)))
        }),
    )?;
    let attach_runtime = runtime.clone();
    globals.set(
        "__attach",
        Func::from(
            move |ctx: Ctx<'_>,
                  ElementId(id): ElementId,
                  ElementId(child): ElementId|
                  -> JsResult<()> {
                upgrade(&attach_runtime, &ctx)?.attach(&ctx, id, child)
            },
        ),
    )?;

    let nullary_style_runtime = runtime.clone();
    globals.set(
        "__applyNullaryStyle",
        Func::from(
            move |ctx: Ctx<'_>, ElementId(id): ElementId, index: u16| -> JsResult<()> {
                let runtime = upgrade(&nullary_style_runtime, &ctx)?;
                runtime.record_op(&ctx, id, SpecOp::NullaryStyle(index))
            },
        ),
    )?;

    let param_style_runtime = runtime.clone();
    globals.set(
        "__applyParamStyle",
        Func::from(
            move |ctx: Ctx<'_>, ElementId(id): ElementId, index: usize, value: Opt<Argument>| {
                let runtime = upgrade(&param_style_runtime, &ctx)?;
                let parameter = crate::components::style::PARAMETERS
                    .get(index)
                    .ok_or_else(|| Exception::throw_type(&ctx, "unknown element method"))?;
                runtime.record_param_style(&ctx, id, parameter, value.0)
            },
        ),
    )?;

    let apply_runtime = runtime.clone();
    globals.set(
        "__apply",
        Func::from(
            move |ctx: Ctx<'_>, ElementId(id): ElementId, name: String, args: Arguments| {
                let runtime = upgrade(&apply_runtime, &ctx)?;
                runtime.apply(&ctx, id, &name, args)
            },
        ),
    )?;

    // Test probes measure argument conversion separately from recording.
    #[cfg(test)]
    {
        globals.set("__benchId", Func::from(|_id: u32| {}))?;
        globals.set("__benchName", Func::from(|_id: u32, _name: String| {}))?;
        globals.set(
            "__benchArgs",
            Func::from(|_id: u32, _name: String, _args: Arguments| {}),
        )?;
    }

    Ok(())
}
