use crate::quickjs::execution::errors::js_setup_error;

use crate::application::dependencies::GitDependencyStore;
use crate::quickjs::ShellRuntime;
#[cfg(test)]
use crate::quickjs::execution::jit::shell_jit_config;
use crate::quickjs::execution::limits;
use crate::quickjs::modules::builtins::{builtin_loader, builtin_resolver};
use crate::quickjs::modules::{AppModules, host as host_modules, standard};
use crate::quickjs::views::nested;
use crate::runtime::CallbackArena;
use crate::runtime::entities::EntityStore;
use crate::runtime::metrics::Metrics;
use crate::view::spec::SpecArena;
use anyhow::{Result, anyhow};
use gpui::App;
use rquickjs::Context as JsContext;
use rquickjs_jit::JitRuntime;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

impl ShellRuntime {
    /// Creates the application's default runtime and makes it available to
    /// shell callbacks registered on this [`App`].
    pub fn new(cx: &mut App) -> Result<Rc<Self>> {
        if Self::global(cx).is_some() {
            return Err(anyhow!(
                "a default gpui-shell runtime is already installed; use ShellRuntime::new_isolated() for an additional VM"
            ));
        }
        let runtime = Self::new_isolated()?;
        runtime.set_global(cx);
        Ok(runtime)
    }

    /// Creates a runtime without installing it as the application's default.
    ///
    /// More than one may be alive on a thread because authority travels on the
    /// call frame rather than in runtime-global state. Use this only when a host
    /// deliberately owns multiple isolated runtimes.
    pub fn new_isolated() -> Result<Rc<Self>> {
        Self::initialize_with_store(GitDependencyStore::for_user()?)
    }

    /// A runtime with the JIT attached, for the tests and benchmarks that
    /// compare against it.
    #[cfg(test)]
    pub(crate) fn new_isolated_jit() -> Result<Rc<Self>> {
        let js_runtime = JitRuntime::builder()
            .config(shell_jit_config()?)
            .build()
            .map_err(|error| anyhow!("failed to start the JavaScript JIT runtime: {error}"))?;
        Self::initialize_runtime(GitDependencyStore::for_user()?, js_runtime)
    }

    #[cfg(test)]
    pub(crate) fn new_isolated_interpreter() -> Result<Rc<Self>> {
        let js_runtime = JitRuntime::builder()
            .build_interpreter()
            .map_err(|error| anyhow!("failed to start the JavaScript interpreter: {error}"))?;
        Self::initialize_runtime(GitDependencyStore::for_user()?, js_runtime)
    }

    #[cfg(test)]
    pub(in crate::quickjs) fn new_isolated_with_dependency_store(
        dependency_store: GitDependencyStore,
    ) -> Result<Rc<Self>> {
        Self::initialize_with_store(dependency_store)
    }

    // HERDR: the plain interpreter. In a long-lived window the JIT's upkeep ran
    // on the main thread and grew with every loaded mod copy (module
    // generations are never freed), freezing the window for seconds; mod JS
    // ran no faster with it outside tight numeric loops.
    fn initialize_with_store(dependency_store: GitDependencyStore) -> Result<Rc<Self>> {
        let js_runtime = JitRuntime::builder()
            .build_interpreter()
            .map_err(|error| anyhow!("failed to start the JavaScript interpreter: {error}"))?;
        Self::initialize_runtime(dependency_store, js_runtime)
    }

    fn initialize_runtime(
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
        // Built-ins precede permitted host modules, which precede application files.
        js_runtime.set_loader(
            (
                standard::resolver(),
                builtin_resolver(),
                host_modules::HostModuleLoader,
                app_modules.clone(),
            ),
            (
                standard::loader(),
                builtin_loader(),
                host_modules::HostModuleLoader,
                app_modules.clone(),
            ),
        );

        limits::apply(&js_runtime);

        let runtime = Rc::new(Self {
            callbacks: RefCell::new(CallbackArena::default()),
            interactive_inline_layout: Cell::new(false),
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
