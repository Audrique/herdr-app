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
    host::modules::{self as host_modules, HostArguments, HostValue},
    runtime::scope,
};

use crate::quickjs::ShellRuntime;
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

/// One asynchronous call, from the arrow the generated module exports.
fn host_async_call<'js>(
    ctx: Ctx<'js>,
    module: String,
    function: String,
    arguments: Rest<HostValue>,
) -> JsResult<Promise<'js>> {
    let arguments = HostArguments::new(arguments.0);
    // Argument checking happens here, on the main thread and inside the calling
    // script's scope, so a refusal is a thrown `TypeError` at the call site
    // rather than a rejected promise the script has to await to hear about.
    let work = host_modules::dispatch_async(&module, &function, &arguments).map_err(|error| {
        Exception::throw_message(&ctx, &format!("`{module}.{function}`: {error}"))
    })?;

    let cancelled = host_modules::modules()
        .get(&module)
        .map_err(|error| Exception::throw_message(&ctx, error.message()))?
        .cancellation_value(&function);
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

/// What an asynchronous host call is called in task diagnostics.
///
/// One name for all of them, because the scheduler's task label is `&'static
/// str` and a module's function names are not. The failure a script sees is
/// unaffected: a rejection carries `module.function` in its message.
const ASYNC_API: &str = "a HostModule's async function";

/// Resolves and loads the modules a host registered.
///
/// Stateless: the registry is read through the calling frame on every resolve,
/// which is what lets two plugins in one runtime see two different module sets.
///
/// A miss is a plain [`JsError::new_resolving`], never a thrown exception. This
/// resolver is not the last in the chain — the application's own files are —
/// and a resolver that throws leaves the exception pending on the context, so
/// the file resolver behind it never gets to answer. `import "./ui.js"` failing
/// with "not a HostModule" is what that mistake looks like.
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
        self.linking.clone().unwrap_or_else(host_modules::modules)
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
        // Only a bare specifier: a relative or rooted path is the application's
        // own file, and answering for one here would let a registered module
        // stand in for a file the author is looking straight at.
        if name.starts_with('.') || name.starts_with('/') {
            return Err(JsError::new_resolving(base, name));
        }

        let registry = self.registry();
        let found = registry
            .get(name)
            .map_err(|_| JsError::new_resolving(base, name))?;
        Ok(format!("{name}{GENERATION_TAG}{}", surface_key(found)))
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
        if surface_key(found) != generation {
            return Err(Exception::throw_message(
                ctx,
                &format!(
                    "the HostModule registry changed while `{module}` was being imported; \
                     export them before loading an application"
                ),
            ));
        }

        let mut source = String::new();
        for function in found.function_names() {
            // `function_names` are the keys a host registered from Rust, and a
            // JavaScript identifier is the one shape that can be exported by
            // name. Refusing here rather than emitting broken source turns a
            // host's typo into a sentence naming it.
            if !is_identifier(function) {
                return Err(Exception::throw_message(
                    ctx,
                    &format!(
                        "HostModule `{module}` registered `{function}`, which is not a \
                         JavaScript identifier and so cannot be exported"
                    ),
                ));
            }
            let _ = if found.is_async(function) {
                writeln!(
                    source,
                    "export const {function} = (...args) => \
                     __host_async_call({module:?}, {function:?}, ...args);"
                )
            } else {
                writeln!(
                    source,
                    "export const {function} = __host_function({module:?}, {function:?});"
                )
            };
        }
        for component in found.component_names() {
            if !is_identifier(component) {
                return Err(Exception::throw_message(
                    ctx,
                    &format!(
                        "HostModule `{module}` component `{component}` is not a JavaScript identifier"
                    ),
                ));
            }
            let _ = writeln!(
                source,
                "export const {component} = globalThis.__gpui.component({module:?}, {component:?});"
            );
        }

        Module::declare(ctx.clone(), name, source)
    }
}

fn surface_key(module: &host_modules::HostModule) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for name in module.function_names() {
        hash.update([u8::from(module.is_async(name))]);
        hash.update(name.as_bytes());
        hash.update([0]);
    }
    for name in module.component_names() {
        hash.update([2]);
        hash.update(name.as_bytes());
        hash.update([0]);
    }
    format!("{:x}", hash.finalize())
}

pub(in crate::quickjs) fn link_key() -> String {
    let registry = host_modules::modules();
    registry
        .module_names()
        .into_iter()
        .map(|name| {
            format!(
                "{name}:{};",
                surface_key(registry.get(name).expect("registered module"))
            )
        })
        .collect()
}

fn is_identifier(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
        && characters.all(|it| it.is_ascii_alphanumeric() || it == '_' || it == '$')
}

/// One export, on its way into the generated module.
///
/// It holds names rather than a closure for the same reason the registry does:
/// the function behind a name is looked up per call, so revoking a module
/// reaches a script that already imported it.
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
                // Release the App borrow before dispatch can re-enter it.
                let runtime = scope::current_runtime()
                    .or_else(|| scope::with_current_app(|cx| ShellRuntime::global(cx)).flatten());
                let dispatched = match &runtime {
                    Some(runtime) => runtime
                        .metrics()
                        .time_native(|| host_modules::dispatch(&module, &function, &arguments)),
                    None => host_modules::dispatch(&module, &function, &arguments),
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
    fn only_a_javascript_identifier_can_be_exported() {
        assert!(is_identifier("quotes"));
        assert!(is_identifier("_watch"));
        assert!(is_identifier("$0"));
        assert!(!is_identifier(""));
        assert!(!is_identifier("2fast"));
        assert!(!is_identifier("watch all"));
        assert!(!is_identifier("watch-all"));
    }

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
