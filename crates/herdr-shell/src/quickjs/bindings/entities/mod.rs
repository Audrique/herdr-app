//! Bind the handles in the JS prelude to retained GPUI state. Native
//! closures hold a weak runtime. Views have separate recursive teardown.

mod calendar;
mod focus;
mod otp;
mod scroll;
mod slider;
mod subscriptions;
mod text;

pub(in crate::quickjs) use calendar::date_to_parts;
pub(in crate::quickjs) use subscriptions::Handler;

use crate::{
    quickjs::ShellRuntime,
    runtime::{
        entities::{EntityHandle, EntityStore},
        scope::{self, ScopePhase},
    },
    view::spec::{Component, SpecId},
};
use rquickjs::{Ctx, Exception, Object, Result as JsResult, function::Func};
use std::rc::Weak;

pub(super) fn install(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    text::install(globals, runtime)?;
    slider::install(globals, runtime)?;
    calendar::install(globals, runtime)?;
    otp::install(globals, runtime)?;
    focus::install(globals, runtime)?;
    scroll::install(globals, runtime)?;
    subscriptions::install(globals, runtime)?;

    let runtime = runtime.clone();
    globals.set(
        "__entity_release",
        Func::from(move |handle: EntityHandle| {
            runtime
                .upgrade()
                .is_some_and(|runtime| runtime.entities().release(handle))
        }),
    )
}

fn element<T: 'static>(
    globals: &Object<'_>,
    runtime: &Weak<ShellRuntime>,
    name: &str,
    kind: &'static str,
    get: fn(&EntityStore, EntityHandle) -> Option<gpui::Entity<T>>,
    build: fn(EntityHandle) -> Component,
) -> JsResult<()> {
    let runtime = runtime.clone();
    globals.set(
        name,
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<SpecId> {
                let store = alive(&ctx, &runtime)?;
                if get(&store.entities(), handle).is_none() {
                    return Err(Exception::throw_type(
                        &ctx,
                        &format!(
                            "this {kind} state has been released and can no longer be rendered"
                        ),
                    ));
                }
                Ok(store.push_component(build(handle)))
            },
        ),
    )
}

// A state allocated on each paint would lose edits and focus at the next frame.
fn refuse_creation_in_render(ctx: &Ctx<'_>, constructor: &str) -> JsResult<()> {
    if matches!(
        scope::current_phase(),
        Some(ScopePhase::Render) | Some(ScopePhase::Layout)
    ) {
        return Err(Exception::throw_type(
            ctx,
            &format!(
                "{constructor} cannot run during render; create state in init() or in an \
                 event handler and keep it on the view"
            ),
        ));
    }
    Ok(())
}

pub(in crate::quickjs) fn entity_limit_reached(ctx: &Ctx<'_>) -> rquickjs::Error {
    Exception::throw_range(
        ctx,
        "the application reached gpui-shell's retained entity limit; release unused handles",
    )
}

fn refuse_mutation_in_render(ctx: &Ctx<'_>, api: &str) -> JsResult<()> {
    if matches!(
        scope::current_phase(),
        Some(ScopePhase::Render) | Some(ScopePhase::Layout)
    ) {
        return Err(Exception::throw_type(
            ctx,
            &format!(
                "{api} cannot run during render or layout; mutate state from an event handler or task"
            ),
        ));
    }
    Ok(())
}

fn alive(ctx: &Ctx<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<std::rc::Rc<ShellRuntime>> {
    runtime
        .upgrade()
        .ok_or_else(|| Exception::throw_message(ctx, "the runtime has shut down"))
}

fn needs_call(ctx: &Ctx<'_>, what: &str) -> rquickjs::Error {
    Exception::throw_type(
        ctx,
        &format!("{what} needs a live host call; call it from render or an event handler"),
    )
}
