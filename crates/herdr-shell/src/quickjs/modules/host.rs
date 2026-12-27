//! Generated exports keep only module and function names. Every call goes
//! through the current mount's registry, even for an import shared by copies.
//! Resolution keys describe export surfaces so validation can fail at link time.

use std::{fmt::Write as _, rc::Rc};

use rquickjs::{
    Ctx, Error as JsError, Exception, IntoJs, Module, Promise, Result as JsResult, Value,
    function::{Func, Rest},
    loader::{ImportAttributes, Loader, Resolver},
    module::Declared,
};

use crate::{
    host::modules::{self as host_modules, ExportKind, HostArguments, HostValue},
    runtime::scope,
};

use crate::quickjs::execution::tasks;

/// Separates the module name from its export-surface fingerprint. Distinct
/// from the `?v=` on application files so the loaders cannot answer for each other.
const GENERATION_TAG: &str = "?m=";

pub fn install(ctx: &Ctx<'_>) -> JsResult<()> {
    let globals = ctx.globals();
    globals.set(
        "__host_function",
        Func::from(|module: String, function: String| Binding { module, function }),
    )?;

    globals.set("__host_async_call", Func::from(host_async_call))
}

fn host_async_call<'js>(
    ctx: Ctx<'js>,
    module: String,
    function: String,
    arguments: Rest<HostValue>,
) -> JsResult<Promise<'js>> {
    let arguments = HostArguments::new(arguments.0);
    // Throw argument errors synchronously, before returning a promise.
    let (work, cancelled) = scope::policy()
        .modules()
        .begin(&module, &function, &arguments)
        .map_err(|error| {
            Exception::throw_message(&ctx, &format!("`{module}.{function}`: {error}"))
        })?;

    tasks::awaiting_cancellable(
        &ctx,
        ASYNC_API,
        async move {
            work.await
                .map_err(|error| format!("`{module}.{function}`: {error}"))
        },
        cancelled,
    )
}

const ASYNC_API: &str = "a HostModule's async function";

/// A miss must leave the context clear for the application file resolver.
#[derive(Clone, Default)]
pub(in crate::quickjs) struct HostModuleLoader {
    linking: Option<Rc<host_modules::HostModules>>,
}

impl HostModuleLoader {
    // A headless link check never evaluates the module or enters a GPUI scope.
    pub(super) fn for_check(policy: &crate::Policy) -> Self {
        Self {
            linking: Some(policy.modules()),
        }
    }

    fn registry(&self) -> Rc<host_modules::HostModules> {
        self.linking
            .clone()
            .unwrap_or_else(|| scope::policy().modules())
    }

    /// Splits a resolved name back into the module and its export surface.
    fn untag(name: &str) -> Option<(&str, &str)> {
        let (module, surface) = name.rsplit_once(GENERATION_TAG)?;
        (!surface.is_empty()).then_some((module, surface))
    }
}

impl Resolver for HostModuleLoader {
    fn resolve<'js>(
        &mut self,
        _ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> JsResult<String> {
        if name.starts_with('.') || name.starts_with('/') {
            return Err(JsError::new_resolving(base, name));
        }

        let registry = self.registry();
        let found = registry
            .get(name)
            .map_err(|_| JsError::new_resolving(base, name))?;
        Ok(format!("{name}{GENERATION_TAG}{}", found.surface_key()))
    }
}

impl Loader for HostModuleLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> JsResult<Module<'js, Declared>> {
        let Some((module, generation)) = Self::untag(name) else {
            // Not a name this resolver produced, so it belongs to a loader
            // further along the chain.
            return Err(JsError::new_loading(name));
        };

        let registry = self.registry();
        let found = registry
            .get(module)
            .map_err(|error| Exception::throw_message(ctx, error.message()))?;
        if found.surface_key() != generation {
            return Err(Exception::throw_message(
                ctx,
                &format!(
                    "the HostModule registry changed while `{module}` was being imported; \
                     export them before loading an application"
                ),
            ));
        }

        let mut source = String::new();
        // A public name such as __host_function must not shadow the loader's
        // own bindings, even while the module is initializing.
        for (index, (export, kind)) in found.exports().enumerate() {
            let _ = write!(source, "const f{index} = ");
            let _ = match kind {
                ExportKind::Function => write!(source, "__host_function({module:?}, {export:?})"),
                ExportKind::Async => write!(
                    source,
                    "(...args) => __host_async_call({module:?}, {export:?}, ...args)"
                ),
                ExportKind::Component => write!(
                    source,
                    "globalThis.__gpui.component({module:?}, {export:?})"
                ),
            };
            let _ = writeln!(source, "; export {{ f{index} as {export} }};");
        }

        Module::declare(ctx.clone(), name, source)
    }
}

pub(in crate::quickjs) fn link_key() -> String {
    scope::policy()
        .modules()
        .iter()
        .map(|module| format!("{}:{};", module.name(), module.surface_key()))
        .collect()
}

struct Binding {
    module: String,
    function: String,
}

impl<'js> IntoJs<'js> for Binding {
    fn into_js(self, ctx: &Ctx<'js>) -> JsResult<Value<'js>> {
        let Self { module, function } = self;
        Func::from(
            move |ctx: Ctx<'_>, arguments: Rest<HostValue>| -> JsResult<HostValue> {
                let arguments = HostArguments::new(arguments.0);
                let invoke = || {
                    scope::policy()
                        .modules()
                        .call(&module, &function, &arguments)
                };
                let dispatched = match scope::current_runtime() {
                    Some(runtime) => runtime.metrics().time_native(invoke),
                    None => invoke(),
                };
                dispatched.map_err(|error| {
                    Exception::throw_message(&ctx, &format!("`{module}.{function}`: {error}"))
                })
            },
        )
        .into_js(ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_reserved_names_are_every_specifier_that_resolves_first() {
        let mut resolving_first: Vec<&str> = crate::quickjs::modules::BUILTIN_SPECIFIERS.to_vec();
        resolving_first.extend_from_slice(crate::quickjs::modules::standard::NAMES);
        resolving_first.sort_unstable();

        let mut reserved = host_modules::RESERVED_SPECIFIERS.to_vec();
        reserved.sort_unstable();

        assert_eq!(
            reserved, resolving_first,
            "a specifier that resolves before this loader must be in \
             RESERVED_SPECIFIERS, or a host can register that name and then \
             never be able to import it. Add it to the list rather than \
             loosening this assertion."
        );
    }

    #[test]
    fn a_resolved_name_round_trips_through_its_generation_tag() {
        assert_eq!(
            HostModuleLoader::untag(&format!("market{GENERATION_TAG}7")),
            Some(("market", "7"))
        );
        assert_eq!(HostModuleLoader::untag("market"), None);
    }
}
