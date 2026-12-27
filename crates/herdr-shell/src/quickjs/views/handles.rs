use crate::quickjs::views::nested::Mutation;
use crate::quickjs::views::refuse_nested_view_mutation;
use crate::quickjs::{NestedViewClass, NestedViewProps, ShellRuntime, upgrade};
use crate::view::spec::{ChildViewSpec, SpecId};
use rquickjs::function::Func;
use rquickjs::{Ctx, Exception, Object, Result as JsResult};
use std::rc::Weak;

pub(in crate::quickjs) fn install(
    globals: &Object<'_>,
    runtime: &Weak<ShellRuntime>,
) -> JsResult<()> {
    let create_view = runtime.clone();
    globals.set(
        "__view_new",
        Func::from(
            move |ctx: Ctx<'_>, class: NestedViewClass, props: NestedViewProps| {
                refuse_nested_view_mutation(&ctx, "cx.new(Class, props)", "create")?;
                let runtime = upgrade(&create_view, &ctx)?;
                runtime.queue_nested_view_creation(&ctx, class.0, props.0)
            },
        ),
    )?;

    let update_view = runtime.clone();
    globals.set(
        "__view_set_props",
        Func::from(move |ctx: Ctx<'_>, token: u32, props: NestedViewProps| {
            refuse_nested_view_mutation(&ctx, "entity.set_props(props)", "update")?;
            let runtime = upgrade(&update_view, &ctx)?;
            runtime
                .queue_nested_mutation(&ctx, token, Mutation::Update(props.0))
                .map(|_| ())
        }),
    )?;

    let release_view = runtime.clone();
    globals.set(
        "__view_release",
        Func::from(move |ctx: Ctx<'_>, token: u32| -> JsResult<bool> {
            refuse_nested_view_mutation(&ctx, "entity.release()", "release")?;
            let runtime = upgrade(&release_view, &ctx)?;
            runtime.queue_nested_mutation(&ctx, token, Mutation::Release)
        }),
    )?;

    let mount_view = runtime.clone();
    globals.set(
        "__child_view",
        Func::from(move |ctx: Ctx<'_>, token: u32| -> JsResult<SpecId> {
            let runtime = upgrade(&mount_view, &ctx)?;
            let handle = runtime.nested_view_for_mount(token).ok_or_else(|| {
                Exception::throw_type(
                    &ctx,
                    "this Entity has been released and can no longer be mounted",
                )
            })?;
            // Resolve and clone before borrowing the arena. The
            // snapshot keeps this entity alive after handle release.
            let view = { runtime.entities().view(handle) }.ok_or_else(|| {
                Exception::throw_type(
                    &ctx,
                    "this Entity has been released and can no longer be mounted",
                )
            })?;
            runtime
                .arena
                .borrow_mut()
                .push_child_view(ChildViewSpec::new(handle, view))
                .map_err(|error| Exception::throw_type(&ctx, &error.to_string()))
        }),
    )?;

    Ok(())
}
