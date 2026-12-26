use crate::quickjs::execution::errors::js_setup_error;

use crate::FrozenComponentRegistry;
use crate::application::dependencies::GitDependencyStore;
use crate::quickjs::ShellRuntime;
use crate::quickjs::bindings::sandbox;
use crate::quickjs::components::random_component_state_proof;
#[cfg(test)]
use crate::quickjs::execution::jit::shell_jit_config;
use crate::quickjs::modules::builtins::{builtin_loader, builtin_resolver};
use crate::quickjs::modules::{AppModules, host as host_modules, standard};
use crate::quickjs::views::nested;
use crate::runtime::CallbackArena;
use crate::runtime::entities::EntityStore;
use crate::runtime::metrics::Metrics;
use crate::view::spec::SpecArena;
use anyhow::{Result, anyhow};
use gpui::App;
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::{Declared, Module};
use rquickjs::{Context as JsContext, Ctx, Error as JsError, Result as JsResult};
use rquickjs_jit::JitRuntime;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// Resolves and loads an application's own modules, and nothing else.
///
/// `FileResolver` from rquickjs is not usable here: it tests candidate paths
/// relative to the process working directory, so an absolute application path
/// never matches. Owning the resolver also puts the sandbox's module policy in
/// one place — a module must live inside the application root, which is what
/// stops `import "../../../etc/passwd"` before it reaches the filesystem.
#[derive(Clone)]
struct RegisteredComponentModule {
    /// The name this catalog answers to, or `None` for the empty catalog, which
    /// answers to nothing.
    specifier: Option<&'static str>,
    source: String,
}

impl Resolver for RegisteredComponentModule {
    fn resolve<'js>(
        &mut self,
        _ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> JsResult<String> {
        if self.specifier == Some(name) {
            Ok(name.to_owned())
        } else {
            Err(JsError::new_resolving_message(
                base,
                name,
                "not the registered component module",
            ))
        }
    }
}

impl Loader for RegisteredComponentModule {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> JsResult<Module<'js, Declared>> {
        if self.specifier != Some(name) {
            return Err(JsError::new_loading_message(
                name,
                "not the registered component module",
            ));
        }
        Module::declare(ctx.clone(), name, self.source.clone())
    }
}

impl ShellRuntime {
    /// Creates the application's default runtime and makes it available to
    /// shell callbacks registered on this [`App`].
    pub fn new(cx: &mut App) -> Result<Rc<Self>> {
        Self::new_with_components(cx, FrozenComponentRegistry::default())
    }

    /// Creates the application's default runtime with a frozen external
    /// component catalog and makes it available to shell callbacks.
    pub fn new_with_components(
        cx: &mut App,
        components: FrozenComponentRegistry,
    ) -> Result<Rc<Self>> {
        if Self::global(cx).is_some() {
            return Err(anyhow!(
                "a default gpui-shell runtime is already installed; use ShellRuntime::new_isolated() for an additional VM"
            ));
        }
        let runtime = Self::new_isolated_with_components(components)?;
        runtime.set_global(cx);
        Ok(runtime)
    }

    /// Creates a runtime without installing it as the application's default.
    ///
    /// More than one may be alive on a thread because authority travels on the
    /// call frame rather than in runtime-global state. Use this only when a host
    /// deliberately owns multiple isolated runtimes.
    pub fn new_isolated() -> Result<Rc<Self>> {
        Self::initialize_with_store(
            FrozenComponentRegistry::default(),
            GitDependencyStore::for_user()?,
        )
    }

    /// A runtime with the JIT attached, for the tests and benchmarks that
    /// compare against it.
    #[cfg(test)]
    pub(crate) fn new_isolated_jit() -> Result<Rc<Self>> {
        let js_runtime = JitRuntime::builder()
            .config(shell_jit_config()?)
            .build()
            .map_err(|error| anyhow!("failed to start the JavaScript JIT runtime: {error}"))?;
        Self::initialize_runtime(
            FrozenComponentRegistry::default(),
            GitDependencyStore::for_user()?,
            js_runtime,
        )
    }

    #[cfg(test)]
    pub(crate) fn new_isolated_interpreter() -> Result<Rc<Self>> {
        let js_runtime = JitRuntime::builder()
            .build_interpreter()
            .map_err(|error| anyhow!("failed to start the JavaScript interpreter: {error}"))?;
        Self::initialize_runtime(
            FrozenComponentRegistry::default(),
            GitDependencyStore::for_user()?,
            js_runtime,
        )
    }

    pub fn new_isolated_with_components(components: FrozenComponentRegistry) -> Result<Rc<Self>> {
        Self::initialize_with_store(components, GitDependencyStore::for_user()?)
    }

    #[cfg(test)]
    pub(in crate::quickjs) fn new_isolated_with_dependency_store(
        dependency_store: GitDependencyStore,
    ) -> Result<Rc<Self>> {
        Self::initialize_with_store(FrozenComponentRegistry::default(), dependency_store)
    }

    // HERDR: the plain interpreter. In a long-lived window the JIT's upkeep ran
    // on the main thread and grew with every loaded mod copy (module
    // generations are never freed), freezing the window for seconds; mod JS
    // ran no faster with it outside tight numeric loops.
    fn initialize_with_store(
        components: FrozenComponentRegistry,
        dependency_store: GitDependencyStore,
    ) -> Result<Rc<Self>> {
        let js_runtime = JitRuntime::builder()
            .build_interpreter()
            .map_err(|error| anyhow!("failed to start the JavaScript interpreter: {error}"))?;
        Self::initialize_runtime(components, dependency_store, js_runtime)
    }

    fn initialize_runtime(
        components: FrozenComponentRegistry,
        dependency_store: GitDependencyStore,
        js_runtime: JitRuntime,
    ) -> Result<Rc<Self>> {
        let jit_enabled = js_runtime.has_jit();
        if jit_enabled {
            js_runtime.jit().suspend()?;
        }
        let entities = EntityStore::try_new()
            .ok_or_else(|| anyhow!("gpui-shell entity store id space is exhausted"))?;
        let context = JsContext::full(&js_runtime).map_err(js_setup_error)?;

        let app_modules = AppModules::default();
        let component_state_proof = random_component_state_proof();
        let component_module = RegisteredComponentModule {
            specifier: components.module_specifier(),
            source: components.javascript_module_source(&component_state_proof),
        };
        // Order is the namespace policy. The runtime's own modules resolve
        // first, so a host cannot take `gpui-kit` or `path` from under a script;
        // the application's files resolve last, so a HostModule cannot be
        // shadowed by a file that happens to share its name. `host_modules`
        // refuses reserved names at registration, which is what turns the first
        // half of that from a silent shadowing into a sentence.
        js_runtime.set_loader(
            (
                component_module.clone(),
                standard::resolver(),
                builtin_resolver(),
                host_modules::HostModuleLoader,
                app_modules.clone(),
            ),
            (
                component_module,
                standard::loader(),
                builtin_loader(),
                host_modules::HostModuleLoader,
                app_modules.clone(),
            ),
        );

        // Resource limits belong to the sandbox policy, but only the engine
        // owns the runtime handle, so the policy hands out values and this is
        // where they are applied. A runaway script must not be able to hold the
        // UI thread (§19.3).
        js_runtime.set_memory_limit(sandbox::memory_limit_bytes());
        js_runtime.set_max_stack_size(sandbox::max_stack_size_bytes());
        js_runtime.set_interrupt_handler(Some(Box::new(sandbox::interrupt_handler())));

        let runtime = Rc::new(Self {
            callbacks: RefCell::new(CallbackArena::default()),
            components,
            component_state_proof,
            interactive_inline_layout: Cell::new(false),
            component_states: RefCell::new(Default::default()),
            pending_component_state_releases: RefCell::new(Vec::new()),
            component_app_effects: Default::default(),
            warned_deprecated_exports: RefCell::new(HashSet::new()),
            arena: RefCell::new(SpecArena::new()),
            templates: RefCell::new(Vec::new()),
            discovery: RefCell::new(None),
            entities: RefCell::new(entities),
            nested: nested::NestedViews::default(),
            initializing_views: RefCell::new(Vec::new()),
            panel_scripts: RefCell::new(HashMap::new()),
            active_context: Cell::new(None),
            code_cache: RefCell::new(BTreeMap::new()),
            source_revision: RefCell::new(None),
            terminal_job_error: RefCell::new(None),
            metrics: Metrics::default(),
            #[cfg(test)]
            test_http_client: RefCell::new(None),
            context,
            app_modules,
            dependency_store,
            next_application_generation: Cell::new(1),
            js_runtime,
        });

        let installed = runtime.install_globals();
        if jit_enabled {
            runtime.js_runtime.jit().resume()?;
        }
        installed?;
        Ok(runtime)
    }
}
