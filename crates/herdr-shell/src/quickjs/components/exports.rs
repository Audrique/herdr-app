use crate::FrozenComponentRegistry;
use crate::quickjs::components::data::{DataResult, PlainDataArguments, state_operation_error};
use crate::quickjs::elements::arguments::Arguments;
use crate::quickjs::{ShellRuntime, upgrade};
use crate::runtime::scope;
use crate::runtime::scope::ScopePhase;
use crate::view::spec::{Component, SpecId};
use rquickjs::function::Func;
use rquickjs::{Ctx, Exception, Object, Result as JsResult};
use std::rc::Weak;

pub(in crate::quickjs) fn install(
    ctx: &Ctx<'_>,
    runtime: &Weak<ShellRuntime>,
    registry: &FrozenComponentRegistry,
) -> JsResult<()> {
    let component_module = Object::new(ctx.clone())?;
    ctx.globals()
        .set("__gpui_components", component_module.clone())?;
    for descriptor in registry.states() {
        for method in descriptor.methods() {
            let method_runtime = runtime.clone();
            let kind = descriptor.kind();
            let method = method.clone();
            component_module.set(
                format!("{}.{}", descriptor.export(), method.name()),
                Func::from(
                    move |ctx: Ctx<'_>,
                          proof: String,
                          handle: u64,
                          arguments: PlainDataArguments|
                          -> JsResult<DataResult> {
                        let runtime = upgrade(&method_runtime, &ctx)?;
                        if proof != runtime.component_state_proof {
                            return Err(Exception::throw_type(
                                &ctx,
                                "state belongs to another runtime",
                            ));
                        }
                        if !method.is_readonly()
                            && matches!(
                                scope::current_phase(),
                                Some(ScopePhase::Render | ScopePhase::Layout)
                            )
                        {
                            return Err(Exception::throw_type(
                                &ctx,
                                "state cannot be changed during render or layout",
                            ));
                        }
                        runtime.flush_component_state_releases();
                        let call = {
                            let store = runtime.component_states.try_borrow().map_err(|_| {
                                Exception::throw_type(&ctx, "state registry is already borrowed")
                            })?;
                            method
                                .prepare(&store, handle, kind, arguments.0)
                                .map_err(|e| state_operation_error(&ctx, e))?
                        };
                        scope::with_current(move |window, cx| call(window, cx))
                            .ok_or_else(|| {
                                Exception::throw_type(
                                    &ctx,
                                    "state operation requires a live host call",
                                )
                            })?
                            .map(DataResult)
                            .map_err(|e| state_operation_error(&ctx, e))
                    },
                ),
            )?;
        }
        let state_runtime = runtime.clone();
        let descriptor = descriptor.clone();
        component_module.set(
            descriptor.export(),
            Func::from(move |ctx: Ctx<'_>, arguments: Arguments| -> JsResult<u64> {
                let runtime = upgrade(&state_runtime, &ctx)?;
                runtime.retained_state_transaction(&ctx, &descriptor, &arguments)
            }),
        )?;
    }
    for (id, descriptor) in registry.registered() {
        for constructor_descriptor in descriptor.constructors() {
            let constructor_runtime = runtime.clone();
            let component_name = descriptor.name();
            let constructor = constructor_descriptor.clone();
            component_module.set(
                constructor_descriptor.export(),
                Func::from(
                    move |ctx: Ctx<'_>, arguments: Arguments| -> JsResult<SpecId> {
                        let runtime = upgrade(&constructor_runtime, &ctx)?;
                        if let Some(deprecation) = &constructor.deprecation() {
                            runtime.warn_deprecated_export(
                                constructor.export(),
                                deprecation.replacement(),
                                deprecation.message(),
                            );
                        }
                        let payload = runtime.component_payload_transaction(
                            &ctx,
                            constructor.export(),
                            constructor.arguments(),
                            &arguments,
                            |arguments| constructor.payload(arguments),
                        )?;
                        let component = crate::view::spec::RegisteredComponentSpec::new(
                            id,
                            component_name,
                            payload,
                        );
                        Ok(runtime.push_node(Component::Registered(component)))
                    },
                ),
            )?;
        }
    }

    Ok(())
}
