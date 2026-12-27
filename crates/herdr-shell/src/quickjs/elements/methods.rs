use crate::quickjs::elements::arguments::{Arguments, StyleArgument};
use crate::quickjs::elements::dispatch::unknown_method;
use crate::quickjs::elements::templates::{instantiate_template_binding, template_owner_binding};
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
            move |ctx: Ctx<'_>, id: u32, name: String| -> JsResult<SpecId> {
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
        Func::from(move |ctx: Ctx<'_>, id: u32, child: u32| -> JsResult<()> {
            upgrade(&attach_runtime, &ctx)?.attach(&ctx, id, child)
        }),
    )?;

    let nullary_style_runtime = runtime.clone();
    globals.set(
        "__applyNullaryStyle",
        Func::from(move |ctx: Ctx<'_>, id: u32, index: u16| -> JsResult<()> {
            let runtime = upgrade(&nullary_style_runtime, &ctx)?;
            runtime.push_op_checked(&ctx, runtime.push_op(id, SpecOp::NullaryStyle(index)))
        }),
    )?;

    let param_style_runtime = runtime.clone();
    globals.set(
        "__applyParamStyle",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, index: usize, value: Opt<StyleArgument>| {
                let runtime = upgrade(&param_style_runtime, &ctx)?;
                runtime.apply_param_style(&ctx, id, index, value.0)
            },
        ),
    )?;

    let apply_runtime = runtime.clone();
    globals.set(
        "__apply",
        Func::from(
            move |ctx: Ctx<'_>, id: u32, name: String, args: Arguments| {
                let runtime = upgrade(&apply_runtime, &ctx)?;
                runtime.apply(&ctx, id, &name, args)
            },
        ),
    )?;

    // The JS body runs between begin and end. An exception aborts the recording.
    globals.set(
        "__template_owner",
        Func::from(template_owner_binding(runtime.clone())),
    )?;
    let end_runtime = runtime.clone();
    globals.set(
        "__template_end",
        Func::from(move |ctx: Ctx<'_>, root: Option<SpecId>| {
            upgrade(&end_runtime, &ctx)?.end_template(&ctx, root)
        }),
    )?;
    let abort_runtime = runtime.clone();
    globals.set(
        "__template_abort",
        Func::from(move |ctx: Ctx<'_>| {
            upgrade(&abort_runtime, &ctx)?.abort_template();
            JsResult::Ok(())
        }),
    )?;
    let instantiate_runtime = runtime.clone();
    globals.set(
        "__template_instantiate",
        Func::from(instantiate_template_binding(instantiate_runtime)),
    )?;
    let text_slot_runtime = runtime.clone();
    globals.set(
        "__text_slot",
        Func::from(move |ctx: Ctx<'_>, argument: u16| {
            upgrade(&text_slot_runtime, &ctx)?.text_slot(&ctx, argument)
        }),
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
