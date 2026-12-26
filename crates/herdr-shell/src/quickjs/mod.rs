//! The QuickJS engine.
//!
//! Elements share a prototype installed by the JavaScript prelude. Each
//! method forwards the element ID and arguments to a Rust operation.

use std::{
    cell::{Cell, RefCell, RefMut},
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    rc::{Rc, Weak},
};

use anyhow::{Context as _, Result, anyhow};
use gpui::{App, AppContext as _, Entity, Global, WeakEntity, Window};
use rquickjs::{
    Array, Context as JsContext, Ctx, Error as JsError, Exception, FromJs, Function, Object,
    Persistent, Result as JsResult, Value,
    function::{Args as JsArgs, Func, Opt, This},
    loader::{BuiltinResolver, ImportAttributes, Loader, ModuleLoader, Resolver},
    module::Declared,
    module::{Declarations, Exports, Module, ModuleDef},
};

use crate::{
    ArgumentDescriptor, ArgumentSchema, ComponentArgument, ComponentCallbackArgument,
    ComponentCallbackValue, ComponentDataValue, ComponentPayload, FrozenComponentRegistry,
    application::dependencies::{GitDependencyStore, MaterializedDependency},
    host::capability::is_openable_url,
    host::policy::Policy,
    materialize::style,
    runtime::entities::{EntityHandle, EntityStore},
    runtime::metrics::Metrics,
    runtime::scope::{self, ScopePhase},
    runtime::value::Bridged,
    runtime::{ApplicationGeneration, CallbackArena, CallbackEntry},
    view::ScriptView,
    view::snapshot::RenderSnapshot,
    view::spec::{CallbackId, ChildViewSpec, Component, SpecArena, SpecId, SpecOp},
};
#[cfg(test)]
use rquickjs_jit::JitConfig;
use rquickjs_jit::JitRuntime;
use smallvec::SmallVec;

/// GPUI uses separate press and release events with the same button data.
pub(crate) struct ButtonEvent {
    button: gpui::MouseButton,
    position: gpui::Point<gpui::Pixels>,
    click_count: usize,
    modifiers: gpui::Modifiers,
}

macro_rules! button_event {
    ($event:ty) => {
        impl From<&$event> for ButtonEvent {
            fn from(event: &$event) -> Self {
                Self {
                    button: event.button,
                    position: event.position,
                    click_count: event.click_count,
                    modifiers: event.modifiers,
                }
            }
        }
    };
}

button_event!(gpui::MouseDownEvent);

button_event!(gpui::MouseUpEvent);

const MAX_MODULE_BYTES: u64 = 8 * 1024 * 1024;

/// A script value that defines a view type — a JS class.
#[derive(Clone)]
pub struct ViewType {
    value: Persistent<Object<'static>>,
    module_lease: Option<ApplicationModuleLease>,
    application: Option<Rc<ApplicationGeneration>>,
}

/// An application entry loaded by one [`ShellRuntime`].
///
/// The JavaScript class stays opaque so hosts cannot bypass initialization,
/// policy, task ownership, or application-generation cleanup. It is a
/// single-mount handle: the owning runtime consumes it on its first mount
/// attempt, including an attempt whose construction or initialization fails.
/// A foreign runtime is rejected before that consumption.
pub struct LoadedApplication {
    runtime: Weak<ShellRuntime>,
    view_type: ViewType,
    mounted: Cell<bool>,
}

impl ViewType {
    /// A view class handed straight to the host rather than read off a
    /// module's default export.
    ///
    /// It holds no module lease: the class object is itself a live reference
    /// into the module that defined it, so QuickJS keeps that module alive for
    /// exactly as long as this does — which a lease taken here would only
    /// duplicate.
    fn from_panel_class(class: Persistent<Object<'static>>) -> Self {
        Self {
            value: class,
            module_lease: None,
            application: scope::current_application_generation(),
        }
    }
}

impl std::fmt::Debug for ViewType {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("ViewType").finish_non_exhaustive()
    }
}

/// One instance of a view type.
#[derive(Clone)]
pub struct ViewObject {
    value: Persistent<Object<'static>>,
    #[allow(dead_code)] // Its drop owns the resolver registration lifetime.
    module_lease: Option<ApplicationModuleLease>,
    application: Option<Rc<ApplicationGeneration>>,
    jit_warm: Rc<Cell<bool>>,
}

impl std::fmt::Debug for ViewObject {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("ViewObject").finish_non_exhaustive()
    }
}

impl ViewObject {
    fn unscoped(value: Persistent<Object<'static>>) -> Self {
        Self {
            value,
            module_lease: None,
            application: None,
            jit_warm: Rc::new(Cell::new(false)),
        }
    }

    fn restore<'js>(self, ctx: &Ctx<'js>) -> JsResult<Object<'js>> {
        self.value.restore(ctx)
    }

    pub(crate) fn application_generation(&self) -> Option<Rc<ApplicationGeneration>> {
        self.application.clone()
    }
}

/// A class or props value captured by a host function without leaking the
/// active QuickJS lifetime into the Rust callback type.
struct NestedViewClass(Persistent<Object<'static>>);

impl<'js> FromJs<'js> for NestedViewClass {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let class = value.as_object().ok_or_else(|| {
            Exception::throw_type(ctx, "cx.new(Class, props) expects a View subclass")
        })?;
        Ok(Self(Persistent::save(ctx, class.clone())))
    }
}

struct NestedViewProps(Persistent<Value<'static>>);

impl<'js> FromJs<'js> for NestedViewProps {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        Ok(Self(Persistent::save(ctx, value)))
    }
}

struct ViewStateCheckpoint(Persistent<Function<'static>>);

mod code_cache;
mod nested;
use nested::Mutation;
mod dock_api;
mod entity_api;
pub(crate) mod host;
mod host_modules;
mod overlay;
pub(crate) mod sandbox;
mod scheduler;

#[cfg(test)]
pub(crate) use scheduler::task_count;

pub(crate) use scheduler::{
    cancel_application_generation as cancel_application_tasks,
    cancel_policy as cancel_policy_tasks, cancel_view as cancel_view_tasks,
};

mod callbacks;
use callbacks::{RenderCall, SubscriptionHandler};
mod lifecycle;
mod modules;
use modules::{AppModules, ApplicationModuleLease, read_module_source};
mod standard;
mod template;
mod theme_api;
mod window_api;

/// Export lists consumed by the module loader and the declarations.
pub(crate) mod exports {
    /// GPUI's own elements and this runtime's script surface.
    pub(crate) const GPUI: &[&str] = &[
        // Views (`ScriptView`).
        "View",
        // Elements GPUI itself draws.
        "div",
        "svg",
        "image",
        // GPUI's own lazy lists. Base's virtual lists live in `gpui-base`;
        // these are GPUI's, and are exported where `div` is.
        "list",
        "uniform_list",
        "PathBuilder",
        "Background",
    ];

    /// Components, layout helpers and the theme, all owned by `gpui-base`.
    pub(crate) const GPUI_BASE: &[&str] = &[
        // Layout.
        "h_flex",
        "v_flex",
        // Controls.
        "Button",
        "Link",
        "Checkbox",
        "Switch",
        "Tabs",
        "Tab",
        "Progress",
        "ProgressTrack",
        "ProgressIndicator",
        "Avatar",
        "AvatarImage",
        "AvatarFallback",
        "Pagination",
        "pagination_items",
        "CalendarState",
        "Accordion",
        "AccordionItem",
        "AccordionHeader",
        "AccordionPanel",
        "AccordionTrigger",
        "Radio",
        "Toggle",
        "RadioGroup",
        "ToggleGroup",
        "Table",
        "TableHeader",
        "TableBody",
        "TableRow",
        "TableHead",
        "TableCell",
        "TableCaption",
        "h_resizable",
        "v_resizable",
        "resizable_panel",
        "Collapsible",
        "Popover",
        "HoverCard",
        "Popup",
        "Select",
        "Combobox",
        "DatePicker",
        "Scrollbar",
        "v_virtual_list",
        "h_virtual_list",
        "VirtualListScrollHandle",
        "ScrollHandle",
        // Text editing.
        "Input",
        "InputState",
        "NumberInput",
        // HERDR: source editor exports in gpui-base.
        "Editor",
        "EditorState",
        "Textarea",
        "TextView",
        "TextareaState",
        "SliderState",
        "Slider",
        "SliderTrack",
        "SliderIndicator",
        "SliderThumb",
        "OtpState",
        "OtpInput",
        // Dock. The area is the state and `dock_area` is one description of
        // it, which is the split `v_virtual_list` already has.
        "DockArea",
        "dock_area",
        "dock_content",
        // Theme (`theme_api`). The theme belongs to `gpui-base`, even though
        // mutation is legal only while a host call supplies the current App.
        "set_theme",
    ];

    /// The performance overlay, owned by `gpui-fps`: the element form, and
    /// the root-owned HUD a script switches on and off.
    pub(crate) const GPUI_FPS: &[&str] = &[
        "fps_monitor",
        "show_fps_monitor",
        "hide_fps_monitor",
        "fps_monitor_visible",
    ];

    /// Shell-owned shared types. Module components are exported from their
    /// host modules rather than through a public generic dispatcher.
    pub(crate) const GPUI_SHELL: &[&str] = &[];
}

/// Defines one `ModuleDef` per built-in module and the loader wiring for all of
/// them, so adding a layer — `gpui-component`, when its components arrive — is
/// a list and a line rather than another copy of the same three impls.
///
/// Every module re-exports values that were built at startup and stashed on
/// `globalThis.__gpui`; the split is in what each one names, not in where the
/// values live.
macro_rules! builtin_modules {
    ($(($module:ident, $specifier:literal, $names:expr)),+ $(,)?) => {
        $(
            struct $module;

            impl $module {
                const SPECIFIER: &'static str = $specifier;
                const NAMES: &'static [&'static str] = $names;
            }

            impl ModuleDef for $module {
                fn declare(declarations: &Declarations) -> JsResult<()> {
                    for name in Self::NAMES {
                        declarations.declare(*name)?;
                    }
                    Ok(())
                }

                fn evaluate<'js>(ctx: &Ctx<'js>, exports: &Exports<'js>) -> JsResult<()> {
                    let module: Object = ctx.globals().get("__gpui")?;
                    for name in Self::NAMES {
                        let value: Value = module.get(*name)?;
                        exports.export(*name, value)?;
                    }
                    Ok(())
                }
            }
        )+

        /// The specifiers a script may import, and nothing else.
        fn builtin_resolver() -> BuiltinResolver {
            BuiltinResolver::default()$(.with_module($module::SPECIFIER))+
        }

        /// Named in the refusal when a bare specifier is not one of them, so a
        /// script written against a different runtime than the one running it
        /// is told which it is talking to rather than only that the import
        /// failed.
        fn builtin_specifiers() -> String {
            [$($module::SPECIFIER),+, crate::DEFAULT_COMPONENT_MODULE]
                .map(|specifier| format!("`{specifier}`"))
                .join(", ")
        }

        fn builtin_loader() -> ModuleLoader {
            ModuleLoader::default()$(.with_module($module::SPECIFIER, $module))+
        }

        /// The built-in specifiers, for the test that keeps
        /// [`crate::RESERVED_SPECIFIERS`] honest.
        #[cfg(test)]
        fn builtin_specifier_list() -> Vec<&'static str> {
            vec![$($module::SPECIFIER),+, crate::DEFAULT_COMPONENT_MODULE]
        }

        /// Which module exports `name`, if any.
        #[cfg(test)]
        fn module_exporting(name: &str) -> Option<&'static str> {
            $(
                if $module::NAMES.contains(&name) {
                    return Some($module::SPECIFIER);
                }
            )+
            None
        }
    };
}

builtin_modules![
    (GpuiModule, "gpui-kit", exports::GPUI),
    (GpuiAliasModule, "gpui", exports::GPUI),
    (GpuiBaseModule, "gpui-base", exports::GPUI_BASE),
    (GpuiShellModule, "gpui-shell", exports::GPUI_SHELL),
    (GpuiFpsModule, "gpui-fps", exports::GPUI_FPS),
];

/// A value a script cannot derive, proving that a retained-state handle came
/// from this runtime's own component module.
///
/// Retained state travels as an ordinary object, the way elements and entities
/// already do, so the proof is what separates a handle the module produced from
/// one a script wrote by hand. That means it must not be reconstructible from
/// anything a script can observe — a process id, a clock, a counter — so it
/// comes from `RandomState`'s OS-seeded keys, the same secret Rust relies on to
/// keep hash maps from being collided on purpose.
fn random_component_state_proof() -> String {
    use std::hash::{BuildHasher as _, Hasher as _, RandomState};

    let mut proof = String::from("gpui-shell-state-");
    for round in 0..2u64 {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u64(round);
        proof.push_str(&format!("{:016x}", hasher.finish()));
    }
    proof
}

type SourceRevision = dyn Fn(&Path) -> Option<u64>;

pub struct ShellRuntime {
    /// Declared first because fields drop in declaration order and every
    /// `Persistent` handle must be released while the context still exists.
    /// QuickJS aborts the process if a value outlives its runtime.
    callbacks: RefCell<CallbackArena<Persistent<Function<'static>>>>,
    components: FrozenComponentRegistry,
    component_state_proof: String,
    interactive_inline_layout: Cell<bool>,
    component_states: RefCell<crate::components::registry::RetainedStateStore>,
    pending_component_state_releases: RefCell<Vec<Rc<ApplicationGeneration>>>,
    pub(crate) component_app_effects: crate::components::registry::AppEffects,
    warned_deprecated_exports: RefCell<HashSet<&'static str>>,
    arena: RefCell<SpecArena>,
    /// Templates the script has defined, indexed by the id its closure keeps.
    ///
    /// An entry is emptied when the application that defined it is released —
    /// a hot reload re-evaluates the module and defines its templates again, so
    /// without that this would grow by one arena per call site per save. The
    /// slot itself stays, because the id is the index.
    templates: RefCell<Vec<Option<Rc<crate::view::spec::Template>>>>,
    /// The template being discovered, while one is. See [`template`].
    discovery: RefCell<Option<template::Discovery>>,
    /// Retained state created by this runtime's scripts, and only this one's.
    /// Declared before `context` for the same reason `callbacks` is: releasing
    /// an entity can run script destructors.
    entities: RefCell<EntityStore>,
    /// Operations requested by a native function are applied immediately
    /// after the enclosing QuickJS entry unlocks the context. The queue is
    /// declared before `context` because it owns persistent JS values.
    nested: nested::NestedViews,
    initializing_views: RefCell<Vec<ViewObject>>,
    /// The panel builders this runtime registered, by their interned name.
    ///
    /// Declared here rather than only in the process-wide
    /// [`PanelRegistry`](gpui_base::dock::PanelRegistry) because a panel the
    /// script *adds* needs the same `serialize`/`deserialize` hooks a restored
    /// one gets, and the registry hands out builders rather than the script
    /// behind them. Each holds a `Persistent` class, so this drops before
    /// `context` like every other field that does.
    panel_scripts: RefCell<HashMap<String, Rc<dock_api::ScriptPanelClass>>>,
    /// A runtime whose opaque QuickJS job queue could not reach an ownership
    /// boundary safely is never entered again. QuickJS exposes no selective
    /// pending-job removal, so terminal quarantine is the only way to prevent
    /// the unfinished wave from later running under another view.
    terminal_job_error: RefCell<Option<String>>,
    /// What the runtime is spending. See [`Self::metrics`].
    metrics: Metrics,
    /// An HTTP client supplied by tests that exercise a loopback server.
    ///
    /// This is deliberately runtime-scoped rather than process state: tests
    /// run concurrently, and changing proxy environment variables would leak
    /// into unrelated runtimes. Production builds do not carry this field and
    /// continue to construct the normal system-configured client in `fetch`.
    #[cfg(test)]
    test_http_client: RefCell<Option<reqwest::blocking::Client>>,
    /// The QuickJS context currently executing, while one is.
    ///
    /// `Context::with` takes the runtime's lock, so calling it from inside a
    /// host function — which is already running under that lock — panics on a
    /// re-entrant borrow. Almost nothing needs to: a host function is handed
    /// the `Ctx` it was called with. The exception is a hook base calls on the
    /// shell's behalf from deep inside an operation the script started, and
    /// `Panel::dump` is one — `dock.dump()` reaches every panel's `serialize()`
    /// with only an `&App` in between.
    ///
    /// A field rather than a thread-local, so two runtimes on one thread cannot
    /// hand each other a context. Safe for the reason [`crate::runtime::scope`]'s
    /// pointers are: it is installed by a frame on the stack and cleared before
    /// that frame returns, so nothing can read it after the borrow it names has
    /// ended.
    active_context: Cell<Option<std::ptr::NonNull<rquickjs::qjs::JSContext>>>,
    // Cached exports must drop before the context, without retaining a copy's policy.
    code_cache: RefCell<BTreeMap<[u8; 32], Vec<Rc<code_cache::CachedCode>>>>,
    source_revision: RefCell<Option<Box<SourceRevision>>>,
    context: JsContext,
    /// Resolver leases for evaluated code versions, shared across copies.
    app_modules: AppModules,
    dependency_store: GitDependencyStore,
    next_application_generation: Cell<u64>,
    /// Held so the context stays alive, and so the module loader can be scoped
    /// to an application directory when one is loaded.
    js_runtime: JitRuntime,
}

struct JitSuspension<'a> {
    jit: &'a rquickjs_jit::Jit,
    active: bool,
}

impl JitSuspension<'_> {
    fn begin(jit: &rquickjs_jit::Jit) -> Result<JitSuspension<'_>> {
        let active = !jit.is_suspended();
        if active {
            jit.suspend()?;
        }
        Ok(JitSuspension { jit, active })
    }

    fn finish(mut self) -> Result<()> {
        if self.active {
            self.jit.resume()?;
        }
        self.active = false;
        Ok(())
    }
}

impl Drop for JitSuspension<'_> {
    fn drop(&mut self) {
        if self.active {
            let _ = self.jit.resume();
        }
    }
}

impl Drop for ShellRuntime {
    fn drop(&mut self) {
        self.flush_component_state_releases();
        // Both hold `Persistent` script values, and a persistent handle
        // released after its runtime aborts the process.
        scheduler::shutdown(self);
        self.callbacks.borrow_mut().clear();
        // Each holds a `Persistent` view class, which must be released while
        // the context is still alive — and the panel registry keeps a second
        // reference to every one of them in an `App` global that outlives this,
        // so clearing the map is not enough on its own.
        for script in self.panel_scripts.borrow().values() {
            script.retire();
        }
        self.panel_scripts.borrow_mut().clear();
        // Retained entities are owned by GPUI but reachable only through this
        // runtime's handles; leaving them registered outlives the app that owns
        // them, which GPUI reports as a leaked handle on shutdown.
        self.entities.borrow_mut().clear();
    }
}

/// The App can find its default runtime without becoming its owner.
///
/// Shell views and host state own runtime lifetime. Once they are gone,
/// `ShellRuntime::new` can replace this expired registration naturally.
struct RuntimeGlobal(Weak<ShellRuntime>);

impl Global for RuntimeGlobal {}

impl ShellRuntime {
    fn with_jit_suspended<T>(&self, operation: impl FnOnce() -> Result<T>) -> Result<T> {
        if !self.js_runtime.has_jit() {
            return operation();
        }
        let jit = self.js_runtime.jit();
        let suspension = JitSuspension::begin(jit)?;
        let result = operation();
        suspension.finish()?;
        result
    }

    /// Supplies host watcher revisions for application roots. Return None for
    /// roots the watcher does not cover; those use a bounded filesystem scan.
    /// Loaded source files are always re-stated, even if watcher events are lost.
    pub fn set_source_revision_provider(&self, provider: impl Fn(&Path) -> Option<u64> + 'static) {
        *self.source_revision.borrow_mut() = Some(Box::new(provider));
    }

    /// Loads an application's JavaScript entry without exposing engine values.
    ///
    /// Reuses evaluated code for an unchanged revision, but returns a fresh
    /// copy lifetime. Constructor/init run when mounted. Module-scope state is
    /// shared by copies and remains alive after the last copy closes.
    pub fn load_application(
        self: &Rc<Self>,
        directory: &Path,
        entry: &str,
    ) -> Result<LoadedApplication> {
        Ok(LoadedApplication {
            runtime: Rc::downgrade(self),
            view_type: self.load_app(directory, entry)?,
            mounted: Cell::new(false),
        })
    }

    /// Creates, initializes and mounts a loaded application as a [`ScriptView`].
    ///
    /// The owner consumes the handle before construction. This makes a failed
    /// attempt terminal too, matching the application-generation cleanup that
    /// construction and initialization failures perform.
    pub fn mount_application(
        self: &Rc<Self>,
        application: &LoadedApplication,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<ScriptView>> {
        anyhow::ensure!(
            application
                .runtime
                .upgrade()
                .is_some_and(|runtime| Rc::ptr_eq(&runtime, self)),
            "loaded application belongs to a different ShellRuntime"
        );
        anyhow::ensure!(
            !application.mounted.replace(true),
            "loaded application has already been mounted"
        );
        self.instantiate_view_with_policy(
            &application.view_type,
            crate::host::policy::default(),
            window,
            cx,
        )
    }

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
        Self::new_isolated_with_components_and_dependency_store(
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
        Self::new_isolated_with_components_dependency_store_and_runtime(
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
        Self::new_isolated_with_components_dependency_store_and_runtime(
            FrozenComponentRegistry::default(),
            GitDependencyStore::for_user()?,
            js_runtime,
        )
    }

    pub fn new_isolated_with_components(components: FrozenComponentRegistry) -> Result<Rc<Self>> {
        Self::new_isolated_with_components_and_dependency_store(
            components,
            GitDependencyStore::for_user()?,
        )
    }

    #[cfg(test)]
    fn new_isolated_with_dependency_store(
        dependency_store: GitDependencyStore,
    ) -> Result<Rc<Self>> {
        Self::new_isolated_with_components_and_dependency_store(
            FrozenComponentRegistry::default(),
            dependency_store,
        )
    }

    // HERDR: the plain interpreter. In a long-lived window the JIT's upkeep ran
    // on the main thread and grew with every loaded mod copy (module
    // generations are never freed), freezing the window for seconds; mod JS
    // ran no faster with it outside tight numeric loops.
    fn new_isolated_with_components_and_dependency_store(
        components: FrozenComponentRegistry,
        dependency_store: GitDependencyStore,
    ) -> Result<Rc<Self>> {
        let js_runtime = JitRuntime::builder()
            .build_interpreter()
            .map_err(|error| anyhow!("failed to start the JavaScript interpreter: {error}"))?;
        Self::new_isolated_with_components_dependency_store_and_runtime(
            components,
            dependency_store,
            js_runtime,
        )
    }

    fn new_isolated_with_components_dependency_store_and_runtime(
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

    pub fn component_registry(&self) -> &FrozenComponentRegistry {
        &self.components
    }

    pub(crate) fn component_entity_kind(&self, handle: EntityHandle) -> Option<&'static str> {
        self.entities.borrow().kind(handle)
    }

    pub(crate) fn with_component_state<T: std::any::Any, R>(
        &self,
        handle: u64,
        kind: &'static str,
        body: impl FnOnce(&T) -> R,
    ) -> anyhow::Result<R> {
        self.flush_component_state_releases();
        let result = self
            .component_states
            .try_borrow()
            .map_err(|_| anyhow!("retained component state is already mutably borrowed"))?
            .with(handle, kind, body);
        self.flush_component_state_releases();
        result
    }

    pub(crate) fn update_component_state<T: std::any::Any, R>(
        self: &Rc<Self>,
        handle: u64,
        kind: &'static str,
        window: &mut Window,
        cx: &mut App,
        body: impl FnOnce(&mut T, &mut Window, &mut App) -> R,
    ) -> anyhow::Result<R> {
        anyhow::ensure!(
            !matches!(
                scope::current_phase(),
                Some(ScopePhase::Render | ScopePhase::Layout)
            ),
            "retained component state cannot be updated during render or layout"
        );
        let (_scope, _) = scope::enter_runtime(self, window, cx, ScopePhase::Event, None);
        self.flush_component_state_releases();
        let result = self
            .component_states
            .try_borrow_mut()
            .map_err(|_| anyhow!("retained component state is already borrowed"))?
            .with_mut(handle, kind, |state| body(state, window, cx));
        self.flush_component_state_releases();
        result
    }

    fn release_component_states(&self, application: &Rc<ApplicationGeneration>) {
        self.pending_component_state_releases
            .borrow_mut()
            .push(application.clone());
        self.flush_component_state_releases();
    }

    fn flush_component_state_releases(&self) {
        loop {
            let pending = std::mem::take(&mut *self.pending_component_state_releases.borrow_mut());
            if pending.is_empty() {
                return;
            }
            let Ok(mut states) = self.component_states.try_borrow_mut() else {
                self.pending_component_state_releases
                    .borrow_mut()
                    .extend(pending);
                return;
            };
            for application in pending {
                states.release_application(&application);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn retained_component_state_count(&self) -> usize {
        self.component_states
            .try_borrow()
            .map_or(0, |states| states.len())
    }

    pub fn type_declarations(&self) -> String {
        crate::typings::type_declarations(&self.components)
    }

    pub fn write_type_declarations(&self, root: &Path) -> std::io::Result<Vec<std::path::PathBuf>> {
        crate::typings::write_type_declarations_with_components(root, &self.components)
    }

    pub(crate) fn set_global(self: &Rc<Self>, cx: &mut App) {
        cx.set_global(RuntimeGlobal(Rc::downgrade(self)));
    }

    /// HERDR: a new VM that becomes the application's default runtime, for a
    /// host replacing one whose copies are still closing. [`Self::new`] refuses
    /// while the previous runtime is alive. Its copies keep it until they finish
    /// closing, and it is freed when the last of them drops it.
    pub fn replace_default(cx: &mut App) -> Result<Rc<Self>> {
        let runtime = Self::new_isolated_with_components(FrozenComponentRegistry::default())?;
        runtime.set_global(cx);
        Ok(runtime)
    }

    /// HERDR: how much of its heap ceiling this VM holds, from 0 to 1.
    ///
    /// Each reload evaluates the application again in the same context, and
    /// QuickJS frees evaluated modules only with the context, so this grows
    /// with every reload. A host can start a new runtime before reaching the
    /// limit.
    pub fn memory_share(&self) -> f64 {
        let used = self.js_runtime.memory_usage().malloc_size.max(0) as f64;
        used / sandbox::memory_limit_bytes() as f64
    }

    pub(crate) fn global(cx: &App) -> Option<Rc<Self>> {
        cx.try_global::<RuntimeGlobal>()
            .and_then(|global| global.0.upgrade())
    }

    /// What the runtime is spending: script renders and materializations, with
    /// the time each took.
    ///
    /// The two counters follow different things — application activity and
    /// frame count — and the gap between them is what the snapshot lifecycle
    /// exists to produce. See [`crate::runtime::metrics`].
    pub(crate) fn metrics(&self) -> &Metrics {
        &self.metrics
    }

    #[cfg(test)]
    pub(crate) fn use_direct_http_for_tests(&self) {
        *self.test_http_client.borrow_mut() = Some(
            standard::direct_test_http_client()
                .expect("the direct test HTTP client should be constructible"),
        );
    }

    #[cfg(test)]
    fn test_http_client(&self) -> Option<reqwest::blocking::Client> {
        self.test_http_client.borrow().clone()
    }

    /// Evaluates a fragment of script in this runtime's context.
    ///
    /// Test-only, and used by one caller: `tests::benchmark` has to time a loop
    /// of bare `__apply` calls to separate the cost of crossing the language
    /// boundary from the cost of what happens on the far side, and a view's
    /// `render()` cannot express that loop without the surrounding element
    /// construction being part of the measurement.
    #[cfg(test)]
    pub(crate) fn eval_for_benchmark(&self, source: &str) -> Result<()> {
        self.with_js(|ctx| ctx.eval::<(), _>(source))
    }

    /// Empties the scratch arena between benchmark rounds.
    ///
    /// A script render resets it on the way in; a benchmark that never renders
    /// would otherwise accumulate every round's nodes and measure the growth of
    /// the arena rather than the cost of writing to it.
    #[cfg(test)]
    pub(crate) fn reset_arena_for_benchmark(&self) {
        self.arena.borrow_mut().reset();
    }

    /// Returns JIT diagnostic counters for the real-process acceptance
    /// benchmark.
    #[cfg(test)]
    pub(crate) fn jit_metrics_for_benchmark(&self) -> rquickjs_jit::JitMetrics {
        self.js_runtime.metrics()
    }

    /// A reading of the two counters, taken now.
    ///
    /// The host gets the reading rather than the instrument: `Metrics` is the
    /// timing side, and a host holding it could reset the counters under a
    /// measurement someone else was taking. Subtract two readings with
    /// [`RuntimeMetrics::since`](crate::RuntimeMetrics::since) to measure an
    /// interval.
    pub fn read_metrics(&self) -> crate::runtime::metrics::RuntimeMetrics {
        self.metrics.read()
    }

    /// This runtime's retained state.
    ///
    /// Scoped to the runtime rather than shared, so one runtime cannot resolve
    /// another's handle — see [`crate::runtime::entities`].
    pub(crate) fn entities(&self) -> RefMut<'_, EntityStore> {
        self.entities.borrow_mut()
    }

    /// Resolves a release entirely under the store borrow, then performs all
    /// GPUI and callback/task retirement after the borrow has ended.
    pub(crate) fn release_view_handle(
        &self,
        handle: EntityHandle,
        cx: &mut impl gpui::AppContext,
    ) -> bool {
        let release = { self.entities().release_view(handle) };
        let Some(release) = release else {
            return false;
        };
        self.purge_released_view_aliases(&release);
        release.retire(cx);
        true
    }

    pub(crate) fn release_application_generation(
        &self,
        application: &Rc<ApplicationGeneration>,
        cx: &mut impl gpui::AppContext,
    ) -> BTreeMap<&'static str, usize> {
        self.component_app_effects.retire(application, cx);
        self.release_component_states(application);
        let release = { self.entities().release_application(application) };
        self.purge_released_view_aliases(&release);
        release.retire(cx);
        let callbacks = cancel_application_tasks(application);
        self.retire_templates(application);
        callbacks
    }

    /// The `Drop`-path counterpart of [`Self::release_application_generation`].
    ///
    /// Application effects are deliberately left to the release subscription
    /// here: their cleanups need an `App`, and this path exists precisely for
    /// callers that have none.
    pub(crate) fn release_application_generation_without_context(
        &self,
        application: &Rc<ApplicationGeneration>,
    ) {
        self.release_component_states(application);
        let release = { self.entities().release_application(application) };
        self.purge_released_view_aliases(&release);
        release.retire_without_context();
        cancel_application_tasks(application);
        self.retire_templates(application);
    }

    fn rollback_retained_since(
        &self,
        entities: crate::runtime::entities::EntityCheckpoint,
        tasks: scheduler::TaskCheckpoint,
        cx: &mut impl gpui::AppContext,
    ) {
        scheduler::rollback_runtime_tasks(tasks);
        let release = { self.entities().rollback(entities) };
        self.purge_released_view_aliases(&release);
        release.retire(cx);
    }

    fn job_queue_error(&self) -> Option<anyhow::Error> {
        self.terminal_job_error
            .borrow()
            .as_ref()
            .map(|message| anyhow!(message.clone()))
    }

    /// Permanently quarantines a runtime with an opaque unfinished job wave.
    fn fail_job_queue(&self) -> anyhow::Error {
        let message = "the QuickJS job queue exceeded gpui-shell's transactional limit; the \
                       script runtime was disabled so pending work cannot cross view authority"
            .to_owned();
        if self.terminal_job_error.borrow().is_none() {
            *self.terminal_job_error.borrow_mut() = Some(message.clone());
            scheduler::shutdown(self);
        }
        anyhow!(message)
    }

    /// Loads `main.js` from an application directory.
    ///
    /// Module resolution is scoped to that directory: an application can import
    /// its own files and the built-in modules, and nothing else. That is
    /// the first half of the sandbox's module policy (design doc §19.1).
    pub(crate) fn load_app(self: &Rc<Self>, dir: &Path, entry: &str) -> Result<ViewType> {
        let root = crate::runtime::resolve_app_root(dir, entry)?;
        let dependencies = if root
            .join(crate::application::plugin::MANIFEST_FILE)
            .is_file()
        {
            let manifest = crate::application::plugin::PluginManifest::read(&root)?;

            self.dependency_store.materialize_all(&manifest)?
        } else {
            BTreeMap::new()
        };

        let revision = self
            .source_revision
            .borrow()
            .as_ref()
            .and_then(|provider| provider(&root));
        let fingerprint = code_cache::fingerprint(&root, entry, &dependencies, revision);
        let cached = self
            .code_cache
            .borrow()
            .get(&fingerprint)
            .and_then(|versions| versions.last())
            .filter(|code| code.sources.current())
            .cloned();
        let application = self.new_application_generation();

        let code = match cached {
            Some(code) => code,
            None => {
                // Declaration generation also walks source directories. Refresh
                // once per revision, not once for every copy of that revision.
                if let Err(error) = self.write_type_declarations(&root) {
                    tracing::debug!(
                        "could not update declarations in {}: {error}",
                        root.display()
                    );
                }
                if let Err(error) = self.dependency_store.link_for_editor(&root, &dependencies) {
                    tracing::debug!(
                        "could not link editor dependencies in {}: {error:#}",
                        root.display()
                    );
                }
                let lease = self
                    .app_modules
                    .register_with_dependencies(root.clone(), dependencies);
                let sources = lease.sources.clone();
                let entry = root.join(entry);
                sources.record(&entry);
                // Module-scope resources belong to code, not whichever copy
                // happened to load it first. Copies still have separate owners.
                let code_application = self.new_application_generation();
                let _application_scope = scope::enter_application(code_application.clone());
                let result = read_module_source(&entry).and_then(|source| {
                    self.load_source_with_lease(
                        &lease.tag(&entry),
                        &source,
                        Some(lease.clone()),
                        Some(code_application.clone()),
                    )
                    .map(|view_type| code_cache::EvaluatedCode {
                        class: view_type.value,
                        lease,
                        _application: code_application.clone(),
                    })
                });
                let cacheable = !sources.transient_failure.get()
                    && result.as_ref().err().is_none_or(|error| {
                        error
                            .downcast_ref::<CodeError>()
                            .is_some_and(|error| error.cacheable)
                    });
                if result.is_err() {
                    self.release_application_generation_without_context(&code_application);
                }
                let code = Rc::new(code_cache::CachedCode {
                    result: result.map_err(|error| format!("{error:#}")),
                    sources,
                });
                if cacheable {
                    self.code_cache
                        .borrow_mut()
                        .entry(fingerprint)
                        .or_default()
                        .push(code.clone());
                }
                code
            }
        };
        match &code.result {
            Ok(code) => Ok(ViewType {
                value: code.class.clone(),
                module_lease: Some(code.lease.clone()),
                application: Some(application),
            }),
            Err(message) => {
                self.release_application_generation_without_context(&application);
                Err(anyhow!(message.clone()))
            }
        }
    }

    fn new_application_generation(&self) -> Rc<ApplicationGeneration> {
        let generation = self.next_application_generation.get();
        self.next_application_generation.set(
            generation
                .checked_add(1)
                .expect("a shell runtime exhausted its application generations"),
        );
        ApplicationGeneration::new(generation)
    }

    /// Evaluates a module and returns its default export, which must be a view
    /// class.
    #[cfg(test)]
    pub(crate) fn load_source(self: &Rc<Self>, name: &str, source: &str) -> Result<ViewType> {
        self.load_source_with_lease(name, source, None, None)
    }

    fn load_source_with_lease(
        self: &Rc<Self>,
        name: &str,
        source: &str,
        module_lease: Option<ApplicationModuleLease>,
        application: Option<Rc<ApplicationGeneration>>,
    ) -> Result<ViewType> {
        self.with_jit_suspended(|| {
            self.with_js(|ctx| {
                let (module, promise) =
                    rquickjs::Module::declare(ctx.clone(), name, source)?.eval()?;
                promise.finish::<()>()?;

                let default: Value = module.get("default")?;
                let Some(class) = default.as_object() else {
                    return Err(Exception::throw_message(
                        ctx,
                        "main.js must `export default` a class that extends View",
                    ));
                };
                Ok(ViewType {
                    value: Persistent::save(ctx, class.clone()),
                    module_lease,
                    application,
                })
            })
        })
    }

    /// Constructs one instance of a view class.
    ///
    /// `init` is where a view creates the state it keeps across frames, and
    /// creating an entity needs a `Window` and an `App`. So construction opens
    /// a scope of its own rather than running in the gap between host calls.
    #[cfg(test)]
    pub(crate) fn instantiate(
        self: &Rc<Self>,
        view_type: &ViewType,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<ViewObject> {
        let application = view_type.application.clone();
        let (_guard, _generation) = scope::enter_with_application(
            self,
            window,
            cx,
            ScopePhase::Event,
            None,
            crate::host::policy::default(),
            application.clone(),
        );
        let instance = match self.construct(view_type) {
            Ok(instance) => instance,
            Err(error) => {
                if let Some(application) = application {
                    self.release_application_generation(&application, cx);
                }
                return Err(error);
            }
        };
        if let Err(error) = self.initialize(&instance, None) {
            if let Some(application) = application {
                self.release_application_generation(&application, cx);
            }
            return Err(error);
        }
        Ok(instance)
    }

    /// Constructs and initializes a script view under its final owner.
    ///
    /// `init()` may start asynchronous work. Creating the GPUI entity first is
    /// what gives those tasks an owner, so a later `cx.notify()` can invalidate
    /// this view and dropping the view can cancel its work.
    #[cfg(test)]
    pub(crate) fn instantiate_view(
        self: &Rc<Self>,
        view_type: &ViewType,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<ScriptView>> {
        self.instantiate_view_with_policy(view_type, crate::host::policy::default(), window, cx)
    }

    pub(crate) fn instantiate_view_with_policy(
        self: &Rc<Self>,
        view_type: &ViewType,
        policy: Rc<crate::host::policy::Policy>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<ScriptView>> {
        let application = view_type.application.clone();
        let (construct_scope, _) = scope::enter_with_application(
            self,
            window,
            cx,
            ScopePhase::Event,
            None,
            policy.clone(),
            application.clone(),
        );
        let object = match self.construct(view_type) {
            Ok(object) => object,
            Err(error) => {
                if let Some(application) = application {
                    self.release_application_generation(&application, cx);
                }
                return Err(error);
            }
        };
        drop(construct_scope);
        let view = cx.new(|_| ScriptView::with_policy(self.clone(), object, policy.clone()));
        let object = view.read(cx).object().clone();

        let (_initialize_scope, _) = scope::enter_with_application(
            self,
            window,
            cx,
            ScopePhase::Event,
            Some(view.clone()),
            policy,
            application.clone(),
        );
        let initialized = self.initialize(&object, None);
        let nested = self.flush_pending_nested_views(window, cx);
        if let Err(error) = initialized.and(nested) {
            if let Some(application) = application {
                self.release_application_generation(&application, cx);
            }
            return Err(error);
        }
        Ok(view)
    }

    pub(crate) fn instantiate_for_view(
        self: &Rc<Self>,
        view_type: &ViewType,
        view: Entity<ScriptView>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<ViewObject> {
        let policy = view.read(cx).policy();
        let application = view_type.application.clone();
        let (_guard, _) = scope::enter_with_application(
            self,
            window,
            cx,
            ScopePhase::Event,
            Some(view),
            policy,
            application.clone(),
        );
        let object = match self.construct(view_type) {
            Ok(object) => object,
            Err(error) => {
                if let Some(application) = application {
                    self.release_application_generation(&application, cx);
                }
                return Err(error);
            }
        };
        let initialized = self.initialize(&object, None);
        let nested = self.flush_pending_nested_views(window, cx);
        if let Err(error) = initialized.and(nested) {
            if let Some(application) = application {
                self.release_application_generation(&application, cx);
            }
            return Err(error);
        }
        Ok(object)
    }

    fn construct(&self, view_type: &ViewType) -> Result<ViewObject> {
        self.with_jit_suspended(|| {
            self.with_js(|ctx| {
                let class = view_type.value.clone().restore(ctx)?;
                let construct: Function = ctx.globals().get("__construct")?;
                let instance: Object = construct.call((class,))?;
                Ok(ViewObject {
                    value: Persistent::save(ctx, instance),
                    module_lease: view_type.module_lease.clone(),
                    application: view_type.application.clone(),
                    jit_warm: Rc::new(Cell::new(false)),
                })
            })
        })
    }

    /// Captures reachable ordinary objects and callable objects without invoking getters.
    /// The returned closure restores descriptors in place only when their
    /// post-update state still permits the required redefinition/deletion,
    /// preserving object identity for callbacks and tasks that already captured
    /// the instance. Private/internal slots, non-configurable additions, and a
    /// property hardened from configurable to non-configurable cannot be
    /// restored by JavaScript reflection.
    /// The checkpoint, for a child that has script to run.
    ///
    /// `update_in_context` returns without calling anything when the instance
    /// has no `update`, so for such a child the walk journals a graph nothing
    /// is going to touch.
    fn checkpoint_view_object_if_updatable(
        &self,
        object: &ViewObject,
    ) -> Result<Option<ViewStateCheckpoint>> {
        let updatable = self.with_js(|ctx| {
            let instance = object.value.clone().restore(ctx)?;
            let update: Value = instance.get("update")?;
            Ok(!(update.is_undefined() || update.is_null()))
        })?;
        if !updatable {
            return Ok(None);
        }
        self.checkpoint_view_object(object).map(Some)
    }

    fn checkpoint_view_object(&self, object: &ViewObject) -> Result<ViewStateCheckpoint> {
        self.with_js(|ctx| {
            let instance = object.value.clone().restore(ctx)?;
            let checkpoint: Function = ctx.globals().get("__checkpoint_view")?;
            let restore: Function = checkpoint.call((instance,))?;
            Ok(ViewStateCheckpoint(Persistent::save(ctx, restore)))
        })
    }

    fn restore_view_object(&self, checkpoint: ViewStateCheckpoint) -> Result<()> {
        self.with_js(|ctx| {
            let restore = checkpoint.0.restore(ctx)?;
            restore.call::<_, ()>(())
        })
    }

    /// Whether `object` is the instance whose `init` is running now.
    pub(super) fn is_initializing<'js>(&self, ctx: &Ctx<'js>, object: &Object<'js>) -> bool {
        self.initializing_views
            .borrow()
            .last()
            .and_then(|view| view.value.clone().restore(ctx).ok())
            .is_some_and(|value| &value == object)
    }

    fn initialize(
        &self,
        object: &ViewObject,
        initial_props: Option<Persistent<Value<'static>>>,
    ) -> Result<()> {
        self.initializing_views.borrow_mut().push(object.clone());
        let initialized = self.with_jit_suspended(|| {
            self.with_js(|ctx| {
                let instance = object.value.clone().restore(ctx)?;
                let initialize: Function = ctx.globals().get("__initialize")?;
                let props = match initial_props {
                    Some(props) => props.restore(ctx)?,
                    None => Value::new_undefined(ctx.clone()),
                };
                initialize.call::<_, ()>((instance, props))
            })
        });
        let initializing = self.initializing_views.borrow_mut().pop();
        debug_assert!(initializing.is_some());
        initialized
    }

    fn update_in_context<'js>(
        &self,
        ctx: &Ctx<'js>,
        object: &ViewObject,
        props: Value<'js>,
    ) -> JsResult<()> {
        let instance = object.value.clone().restore(ctx)?;
        let update: Value = instance.get("update")?;
        if update.is_undefined() || update.is_null() {
            return Ok(());
        }
        let update = update.as_function().ok_or_else(|| {
            Exception::throw_type(ctx, "a nested view's update property must be a function")
        })?;
        update.call::<_, ()>((This(instance), props))
    }

    /// Runs the script's `render` and freezes what it described.
    ///
    /// This is the only path into the VM's render function, and it is called
    /// only when a view says its description may be out of date — never once
    /// per frame. Everything it produces belongs to the returned snapshot:
    /// the element descriptions, the root, and the handlers registered while
    /// building it.
    ///
    /// The build is transactional. The scratch arena and an open callback
    /// generation are staging; they are published together at the end, and a
    /// script that throws discards both, leaving whatever snapshot the caller
    /// already had untouched.
    pub(crate) fn build_snapshot(
        self: &Rc<Self>,
        object: &ViewObject,
        view: Option<Entity<ScriptView>>,
        policy: Rc<crate::host::policy::Policy>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<RenderSnapshot> {
        // One theme sync per description makes cx.theme() a JS-only cache read.
        // The native snapshot crosses the boundary only when this revision
        // changes, rather than once per component asking for the theme.
        crate::materialize::theme_tokens::sync(cx);
        self.arena.borrow_mut().reset();
        let callbacks = self.callbacks.borrow_mut().begin();

        let first_render = !object.jit_warm.get();
        let render = || {
            self.metrics.time_script_render(|| {
                let (_guard, generation) = scope::enter_with_application(
                    self,
                    window,
                    cx,
                    ScopePhase::Render,
                    view.clone(),
                    policy.clone(),
                    object.application_generation(),
                );
                (self.call_render(object, generation), policy)
            })
        };
        let (root, policy) = if first_render {
            self.with_jit_suspended(|| Ok(render()))?
        } else {
            render()
        };

        let root = match root {
            Ok(root) => {
                object.jit_warm.set(true);
                root
            }
            Err(error) => {
                self.callbacks.borrow_mut().abort();
                self.arena.borrow_mut().reset();
                if let Some(view) = view {
                    scheduler::drain_after_render(self, view, policy, window, cx);
                }
                return Err(error);
            }
        };

        self.callbacks.borrow_mut().commit();
        // Taking the arena publishes the description and leaves a fresh scratch
        // arena behind, so the snapshot owns its nodes outright rather than
        // sharing them with the next build.
        let arena = std::mem::take(&mut *self.arena.borrow_mut());
        let snapshot = RenderSnapshot::new(
            self,
            callbacks,
            root,
            arena,
            object.application_generation(),
            view.as_ref().map(Entity::downgrade),
        );

        // Promise callbacks only run when the host drains QuickJS's job queue.
        // That drain is deferred to the event loop rather than run here: a
        // continuation is application code of unbounded length, and a render is
        // the last path it belongs on. It costs one check when nothing is
        // queued, which is the usual case.
        if let Some(view) = view {
            scheduler::drain_after_render(self, view, policy, window, cx);
        }

        Ok(snapshot)
    }

    /// Runs the script and returns the element description as text.
    ///
    /// The description is plain data, so interface structure can be asserted in
    /// tests that never paint a frame. This runs the script; to read a
    /// description that has already been built, use
    /// [`RenderSnapshot::debug_tree`] instead — that path never enters the VM.
    #[cfg(test)]
    pub(crate) fn render_to_spec(
        self: &Rc<Self>,
        object: &ViewObject,
        view: Option<Entity<ScriptView>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<String> {
        let policy = view
            .as_ref()
            .map(|view| view.read(cx).policy())
            .unwrap_or_else(crate::host::policy::default);
        Ok(self
            .build_snapshot(object, view, policy, window, cx)?
            .debug_tree())
    }

    /// Releases the handlers registered while one snapshot was built.
    ///
    /// Called by [`RenderSnapshot`] as it drops, which is what ties handler
    /// lifetime to snapshot lifetime rather than to a frame.
    pub(crate) fn retire_callbacks(&self, generation: u64) {
        self.callbacks.borrow_mut().retire(generation);
    }

    /// Retires every callback registered by one retained view, including
    /// generations still held by a rendered frame.
    pub(crate) fn retire_view_callbacks(&self, entity_id: gpui::EntityId) {
        self.callbacks.borrow_mut().retain(|entry| {
            entry
                .view
                .as_ref()
                .is_none_or(|owner| owner.entity_id() != entity_id)
        });
    }

    /// How many handlers are callable right now. See [`CallbackArena::len`].
    #[cfg(test)]
    pub(crate) fn live_callbacks(&self) -> usize {
        self.callbacks.borrow().len()
    }

    #[cfg(test)]
    pub(crate) fn live_callback_ids(&self) -> Vec<CallbackId> {
        self.callbacks.borrow().ids()
    }

    /// Describe only the visible rows. As with dock chrome, layout uses an
    /// isolated arena and prohibits notifications and retained state. Never
    /// drain promise jobs here since they can reenter GPUI during layout.
    pub(crate) fn render_virtual_items(
        self: &Rc<Self>,
        id: CallbackId,
        get_key: CallbackId,
        range: std::ops::Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<crate::view::spec::ItemSpecs> {
        let key_entry = self.callbacks.borrow().get(get_key)?;
        let RenderCall {
            entry,
            generation,
            _guard,
        } = self
            .enter_callback(id, ScopePhase::Layout, window, cx)
            .ok()?;
        let temporary = TemporarySpecArena::enter(self);

        let described = self.with_js(|ctx| {
            let handler = entry.value.clone().restore(ctx)?;
            let key_handler = key_entry.value.clone().restore(ctx)?;
            let payload = Object::new(ctx.clone())?;
            payload.set("start", range.start)?;
            payload.set("end", range.end)?;
            let produced: Value =
                handler.call((payload, context_object(ctx, ContextBinding::Call(generation))?))?;
            let items = produced.into_array().ok_or_else(|| {
                Exception::throw_type(
                    ctx,
                    "a virtual list's item renderer must return an array of elements, one per item in the range it was given",
                )
            })?;
            let mut roots = SmallVec::new();
            for item in items.iter::<Value>() {
                roots.push(element_id(ctx, &item?)?);
            }
            let mut keys = Vec::new();
            keys.try_reserve_exact(range.len()).map_err(|_| {
                Exception::throw_range(ctx, "the virtual list item-key table could not be allocated")
            })?;
            let mut unique = HashSet::new();
            for index in range.clone() {
                let key: String = key_handler.call((index,))?;
                if !unique.insert(key.clone()) {
                    return Err(Exception::throw_type(
                        ctx,
                        &format!("virtual list get_key returned duplicate key `{key}` in one visible range"),
                    ));
                }
                keys.push(key);
            }
            Ok((roots, keys))
        });
        let arena = temporary.finish();

        match described {
            Ok((roots, keys)) => Some(crate::view::spec::ItemSpecs::new(arena, roots, keys)),
            Err(error) => {
                tracing::error!("error in virtual list item renderer: {error}");
                None
            }
        }
    }

    /// Cache a successful null as empty chrome, but never cache a missing or
    /// failing handler (outer None). The arena lives as long as the cached root.
    pub(super) fn describe_dock_chrome(
        self: &Rc<Self>,
        id: CallbackId,
        payload: &serde_json::Value,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(SpecArena, Option<SpecId>)> {
        self.metrics.time_frame_script(|| {
            let RenderCall {
                entry,
                generation,
                _guard,
            } = self
                .enter_callback(id, ScopePhase::Layout, window, cx)
                .ok()?;
            let temporary = TemporarySpecArena::enter(self);

            let described = self.with_js(|ctx| {
                let handler = entry.value.clone().restore(ctx)?;
                let produced: Value = handler.call((
                    dock_api::to_js(ctx, payload)?,
                    context_object(ctx, ContextBinding::Call(generation))?,
                ))?;
                if produced.is_null() || produced.is_undefined() {
                    return Ok(None);
                }
                element_id(ctx, &produced).map(Some)
            });
            let arena = temporary.finish();

            match described {
                Ok(root) => Some((arena, root)),
                Err(error) => {
                    tracing::error!("error in a dock chrome handler: {error}");
                    None
                }
            }
        })
    }

    /// Teaches the panel registry to rebuild `panel` from `class`, and answers
    /// with the interned name it registered under.
    pub(super) fn register_panel_class(
        self: &Rc<Self>,
        ctx: &Ctx<'_>,
        panel: &str,
        view_type: ViewType,
    ) -> JsResult<String> {
        let policy = scope::current_policy().ok_or_else(|| {
            Exception::throw_type(
                ctx,
                "DockArea.register_panel(name, Class) needs a live host call; call it from init() or an event handler",
            )
        })?;
        let application = policy.application().to_owned();
        let script = Rc::new(dock_api::ScriptPanelClass::new(
            Rc::downgrade(self),
            view_type,
            policy,
        ));

        let name = scope::with_current_app(|cx| {
            crate::view::dock::register_panel(&application, panel, script.clone(), cx)
        })
        .ok_or_else(|| {
            Exception::throw_type(
                ctx,
                "DockArea.register_panel(name, Class) needs a live host call; call it from init() or an event handler",
            )
        })?;

        self.panel_scripts
            .borrow_mut()
            .insert(name.to_owned(), script);
        Ok(name.to_owned())
    }

    /// The script behind an already-registered panel name.
    ///
    /// A panel the script *adds* gets the same `serialize`/`deserialize` hooks
    /// a restored one does — otherwise a layout would round-trip only after a
    /// restart, which is the one time nobody is watching.
    pub(super) fn panel_script(
        &self,
        name: &str,
    ) -> Option<Rc<dyn crate::view::dock::PanelScript>> {
        self.panel_scripts
            .borrow()
            .get(name)
            .map(|script| script.clone() as Rc<dyn crate::view::dock::PanelScript>)
    }

    /// One panel's `serialize()`, or `None` for a panel that has none.
    ///
    /// No scope is opened, and none can be: `Panel::dump` is a read, so there
    /// is no `&mut Window` to open one with. A `serialize()` that calls back
    /// into the host therefore fails the way any host call outside a scope
    /// does, which is the contract this method's caller documents.
    pub(super) fn call_panel_serialize(&self, object: &ViewObject) -> Option<serde_json::Value> {
        let produced = self.with_js_nested(|ctx| {
            let instance = object.value.clone().restore(ctx)?;
            let Some(serialize) = instance.get::<_, Option<Function>>("serialize")? else {
                return Ok(None);
            };
            let produced: Value = serialize.call((This(instance),))?;
            if produced.is_null() || produced.is_undefined() {
                return Ok(None);
            }
            host::to_json(ctx, &produced, 0).map(Some)
        });

        match produced {
            Ok(value) => value,
            Err(error) => {
                tracing::error!("error in a dock panel's serialize(): {error}");
                None
            }
        }
    }

    /// Hands a persisted payload to one panel's `deserialize(data)`.
    pub(super) fn call_panel_deserialize(
        self: &Rc<Self>,
        view: &Entity<ScriptView>,
        data: &serde_json::Value,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (object, policy, application) = {
            let view = view.read(cx);
            (
                view.object().clone(),
                view.policy(),
                view.application_generation(),
            )
        };

        let (_guard, _) = scope::enter_with_application(
            self,
            window,
            cx,
            ScopePhase::Event,
            Some(view.clone()),
            policy,
            application,
        );

        let result = self.with_js_nested(|ctx| {
            let instance = object.value.clone().restore(ctx)?;
            let Some(deserialize) = instance.get::<_, Option<Function>>("deserialize")? else {
                return Ok(());
            };
            deserialize.call::<_, ()>((This(instance), dock_api::to_js(ctx, data)?))
        });
        if let Err(error) = result {
            tracing::error!("error in a dock panel's deserialize(data): {error}");
        }
        // The view described itself before the payload arrived, so what it
        // described is now out of date.
        view.update(cx, |view, cx| view.refresh(cx));
    }

    pub(crate) fn dispatch_component_callback_value(
        self: &Rc<Self>,
        id: CallbackId,
        arguments: &[ComponentCallbackArgument],
        window: &mut Window,
        cx: &mut App,
    ) -> Result<ComponentCallbackValue> {
        self.dispatch_component_event(id, EventArguments::Scalar(arguments), window, cx)
    }
    pub(crate) fn dispatch_component_event_data(
        self: &Rc<Self>,
        id: CallbackId,
        arguments: &[ComponentDataValue],
        window: &mut Window,
        cx: &mut App,
    ) -> Result<ComponentCallbackValue> {
        self.dispatch_component_event(id, EventArguments::Data(arguments), window, cx)
    }

    fn dispatch_component_event(
        self: &Rc<Self>,
        id: CallbackId,
        arguments: EventArguments<'_>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<ComponentCallbackValue> {
        let RenderCall {
            entry,
            generation,
            _guard,
        } = self.enter_callback(id, ScopePhase::Event, window, cx)?;
        let result = self.with_js(|ctx| {
            let handler = entry.value.clone().restore(ctx)?;
            let mut js_arguments = JsArgs::new(ctx.clone(), arguments.len() + 1);
            match arguments {
                EventArguments::Scalar(values) => {
                    for value in values {
                        js_arguments.push_arg(callback_argument_to_js(ctx, value)?)?;
                    }
                }
                EventArguments::Data(values) => {
                    for value in values {
                        js_arguments.push_arg(component_data_into_js(ctx, value)?)?;
                    }
                }
            }
            js_arguments.push_arg(context_object(ctx, ContextBinding::Call(generation))?)?;
            let value: Value<'_> = handler.call_arg(js_arguments)?;
            if value.is_null() || value.is_undefined() {
                Ok(ComponentCallbackValue::Null)
            } else if let Some(value) = value.as_bool() {
                Ok(ComponentCallbackValue::Boolean(value))
            } else if let Some(value) = value.as_number().filter(|value| value.is_finite()) {
                Ok(ComponentCallbackValue::Number(value))
            } else if let Some(value) = value.as_string() {
                Ok(ComponentCallbackValue::String(value.to_string()?))
            } else {
                Err(Exception::throw_type(
                    ctx,
                    "component callbacks may only return null, boolean, finite number, or string",
                ))
            }
        });
        scheduler::drain_runtime_jobs(self, window, cx);
        result
    }

    pub(crate) fn dispatch_component_data_callback(
        self: &Rc<Self>,
        id: CallbackId,
        arguments: &[ComponentCallbackArgument],
        window: &mut Window,
        cx: &mut App,
    ) -> Result<ComponentDataValue> {
        self.metrics.time_frame_script(|| {
            let RenderCall {
                entry,
                generation,
                _guard,
            } = self.enter_callback(id, ScopePhase::Layout, window, cx)?;
            let temporary = TemporarySpecArena::enter(self);

            let result = self.with_js(|ctx| {
                let handler = entry.value.clone().restore(ctx)?;
                let mut args = JsArgs::new(ctx.clone(), arguments.len() + 1);
                push_component_callback_arguments(ctx, &mut args, arguments)?;
                args.push_arg(context_object(ctx, ContextBinding::Call(generation))?)?;
                let value: Value = handler.call_arg(args)?;
                component_data_from_js(ctx, value, 0, &mut ComponentDataBudget::default())
            });
            drop(temporary.finish());
            result
        })
    }

    pub(crate) fn dispatch_component_element_callback(
        self: &Rc<Self>,
        id: CallbackId,
        arguments: &[ComponentCallbackArgument],
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Option<gpui::AnyElement>> {
        self.metrics.time_frame_script(|| {
            let RenderCall {
                entry,
                generation,
                _guard,
            } = self.enter_callback(id, ScopePhase::Layout, window, cx)?;
            let temporary = TemporarySpecArena::enter(self);

            let described = self.with_js(|ctx| {
                let handler = entry.value.clone().restore(ctx)?;
                let mut args = JsArgs::new(ctx.clone(), arguments.len() + 1);
                push_component_callback_arguments(ctx, &mut args, arguments)?;
                args.push_arg(context_object(ctx, ContextBinding::Call(generation))?)?;
                let value: Value = handler.call_arg(args)?;
                if value.is_null() || value.is_undefined() {
                    Ok(None)
                } else {
                    element_id(ctx, &value).map(Some)
                }
            });
            let arena = temporary.finish();
            match described {
                Ok(Some(root)) => {
                    crate::materialize::try_materialize_subtree(self, &arena, root, window, cx)
                        .map(Some)
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            }
        })
    }

    pub(crate) fn dispatch_component_element_data_callback(
        self: &Rc<Self>,
        id: CallbackId,
        arguments: &[ComponentDataValue],
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Option<gpui::AnyElement>> {
        self.dispatch_inline_element_data(id, arguments, false, window, cx)
    }

    pub(crate) fn dispatch_inline_element_data(
        self: &Rc<Self>,
        id: CallbackId,
        arguments: &[ComponentDataValue],
        interactive: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Option<gpui::AnyElement>> {
        self.metrics.time_frame_script(|| {
            let RenderCall {
                entry,
                generation,
                _guard,
            } = self.enter_callback(id, ScopePhase::Layout, window, cx)?;
            let temporary = TemporarySpecArena::enter(self);

            let callback_generation = if interactive {
                anyhow::ensure!(
                    !self.callbacks.borrow().is_building(),
                    "inline renderer cannot nest callback recording"
                );
                Some(self.callbacks.borrow_mut().begin())
            } else {
                None
            };
            struct CallbackGuard<'a> {
                runtime: &'a ShellRuntime,
                previous: bool,
                active: bool,
            }
            impl Drop for CallbackGuard<'_> {
                fn drop(&mut self) {
                    self.runtime.interactive_inline_layout.set(self.previous);
                    if self.active {
                        self.runtime.callbacks.borrow_mut().abort();
                    }
                }
            }
            let mut callbacks = CallbackGuard {
                runtime: self,
                previous: self.interactive_inline_layout.replace(interactive),
                active: interactive,
            };
            let described = self.with_js(|ctx| {
                let handler = entry.value.clone().restore(ctx)?;
                let mut args = JsArgs::new(ctx.clone(), arguments.len() + 1);
                for argument in arguments {
                    args.push_arg(component_data_into_js(ctx, argument)?)?;
                }
                args.push_arg(context_object(ctx, ContextBinding::Call(generation))?)?;
                let value: Value = handler.call_arg(args)?;
                if value.is_null() || value.is_undefined() {
                    Ok(None)
                } else {
                    element_id(ctx, &value).map(Some)
                }
            });
            let arena = temporary.finish();
            match described {
                Ok(Some(root)) => {
                    if let Some(generation) = callback_generation {
                        self.callbacks.borrow_mut().commit();
                        callbacks.active = false;
                        let snapshot = RenderSnapshot::new(
                            self,
                            generation,
                            root,
                            arena,
                            entry.application.clone(),
                            entry.view.clone(),
                        );
                        let element = crate::materialize::try_materialize_subtree(
                            self,
                            snapshot.arena(),
                            root,
                            window,
                            cx,
                        )?;
                        use gpui::{InteractiveElement as _, IntoElement as _, ParentElement as _};
                        // The frame's event table holds the lease until the next frame replaces it.
                        Ok(Some(
                            gpui::div()
                                .child(element)
                                .on_mouse_move(move |_, _, _| {
                                    let _ = &snapshot;
                                })
                                .into_any_element(),
                        ))
                    } else {
                        crate::materialize::try_materialize_subtree(self, &arena, root, window, cx)
                            .map(Some)
                    }
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            }
        })
    }

    pub(crate) fn with_component_callback_event<R>(
        self: &Rc<Self>,
        id: CallbackId,
        window: &mut Window,
        cx: &mut App,
        body: impl FnOnce(&mut Window, &mut App) -> Result<R>,
    ) -> Result<R> {
        if let Some(phase) = scope::current_phase() {
            anyhow::ensure!(
                phase.allows_notify(),
                "component window effects are not allowed during the `{}` phase",
                phase.as_str()
            );
        }
        let _call = self.enter_callback(id, ScopePhase::Event, window, cx)?;
        body(window, cx)
    }

    /// Renders once, and on a "not a function" failure renders again with the
    /// diagnostic prototype installed so the error can name the method and
    /// suggest a correction. See the prelude for why this is two passes.
    fn call_render(&self, object: &ViewObject, generation: u64) -> Result<SpecId> {
        match self.call_render_once(object, generation) {
            Ok(id) => Ok(id),
            Err(error) if error.to_string().contains("not a function") => {
                self.set_diagnostics(true);
                self.arena.borrow_mut().reset();
                // The first attempt already recorded handlers into the open
                // generation; the retry describes the same tree again, so it
                // must start from an empty index space.
                self.callbacks.borrow_mut().rollback();
                let diagnosed = self.call_render_once(object, generation);
                self.set_diagnostics(false);
                match diagnosed {
                    Ok(id) => Ok(id),
                    Err(better) => Err(better),
                }
            }
            Err(error) => Err(error),
        }
    }

    fn set_diagnostics(&self, enabled: bool) {
        let _ = self.with_js(|ctx| ctx.globals().set("__diagnostics", enabled));
    }

    fn call_render_once(&self, object: &ViewObject, generation: u64) -> Result<SpecId> {
        self.with_js(|ctx| {
            let prepare_theme: Function = ctx.globals().get("__prepare_theme")?;
            prepare_theme.call::<_, ()>(())?;
            let instance = object.value.clone().restore(ctx)?;
            let render: Function = instance.get("render").map_err(|_| {
                Exception::throw_message(ctx, "view class has no render(cx) method")
            })?;
            let produced: Value = render.call((
                This(instance),
                context_object(ctx, ContextBinding::Call(generation))?,
            ))?;
            element_id(ctx, &produced)
        })
    }

    /// Runs `body` inside the JS context, flattening any exception into an
    /// ordinary error carrying the script's message and stack.
    fn with_js<T>(&self, body: impl FnOnce(&Ctx<'_>) -> JsResult<T>) -> Result<T> {
        if let Some(error) = self.job_queue_error() {
            return Err(error);
        }
        let pending_checkpoint = self.nested.checkpoint();
        sandbox::begin_host_execution();
        let result = self.context.with(|ctx| {
            // Restored rather than cleared, because a `with_js` reached from
            // inside a host call is the case this exists for.
            let outer = self.active_context.replace(Some(ctx.as_raw()));
            let produced = match body(&ctx) {
                Ok(value) => Ok(value),
                Err(error) => Err(CodeError::capture(&ctx, error).into()),
            };
            self.active_context.set(outer);
            produced
        });
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                self.nested.rollback(pending_checkpoint);
                Err(error)
            }
        }
    }

    /// Runs `body` against the context already executing, when one is.
    ///
    /// For a hook base calls on the shell's behalf from inside an operation the
    /// script started: the runtime's lock is already held, so asking
    /// [`Self::with_js`] for it again would panic on a re-entrant borrow.
    /// Outside such a call this is exactly `with_js`.
    ///
    /// It deliberately does not re-enter the sandbox's host-execution guard or
    /// take a pending-operation checkpoint. The call it is nested inside took
    /// both, and they are what that call will unwind to.
    fn with_js_nested<T>(&self, body: impl FnOnce(&Ctx<'_>) -> JsResult<T>) -> Result<T> {
        let Some(raw) = self.active_context.get() else {
            return self.with_js(body);
        };
        // Safe under the same condition `Ctx::from_raw` names: the runtime's
        // lock is held for as long as the call that installed this pointer is
        // on the stack, and this borrow does not outlive `body`.
        let ctx = unsafe { Ctx::from_raw(raw) };
        match body(&ctx) {
            Ok(value) => Ok(value),
            Err(error) => Err(anyhow!("{}", describe(&ctx, error))),
        }
    }

    /// Opens a detached node that collects the declarations of one state style.
    fn begin_state(&self, ctx: &Ctx<'_>, id: SpecId, name: &str) -> JsResult<SpecId> {
        let interned = match name {
            "hover" => "hover",
            "active" => "active",
            "focus" => "focus",
            // Not a runtime state, but the same mechanism: a detached node
            // collecting ordinary style methods. A `SliderIndicator` draws its
            // filled part from this one.
            "range_style" => "range_style",
            // An `OtpInput`'s three: one template for every cell, one layered
            // on the cell taking the next digit, and one for the caret in it.
            "cell_style" => "cell_style",
            "cell_active_style" => "cell_active_style",
            "caret_style" => "caret_style",
            other => {
                return Err(Exception::throw_type(
                    ctx,
                    &format!(
                        "unknown state style `{other}`; expected hover, active, focus, \
                         range_style, cell_style, cell_active_style or caret_style"
                    ),
                ));
            }
        };

        let node = self.arena.borrow_mut().push(Component::Div);
        self.arena
            .borrow_mut()
            .claim(node)
            .map_err(|error| Exception::throw_type(ctx, &error.to_string()))?;
        self.push_op_checked(ctx, self.push_op(id, SpecOp::StateStyle(interned, node)))?;
        Ok(node)
    }

    /// Fills a named element slot, detaching the element from the tree.
    ///
    /// The same `claim` a state style's declarations use: an element a
    /// component renders in a place of its own must not also be rendered among
    /// its children, and a script that tries to use it twice gets an error
    /// rather than a duplicate.
    fn fill_slot(&self, ctx: &Ctx<'_>, id: SpecId, name: &str, element: SpecId) -> JsResult<()> {
        let interned = match name {
            "content" => "content",
            "image" => "image",
            "fallback" => "fallback",
            "header" => "header",
            "footer" => "footer",
            "panel" => "panel",
            "trigger" => "trigger",
            // A number input's three. Unlike the two above, none of them is
            // optional in practice: base's step buttons are unstyled, so an
            // undecorated one is invisible and unhittable, and the frame has no
            // editor of its own.
            "input" => "input",
            "decrement_button" => "decrement_button",
            "increment_button" => "increment_button",
            other => {
                return Err(Exception::throw_type(
                    ctx,
                    &format!("unknown element slot `{other}`"),
                ));
            }
        };

        self.arena
            .borrow_mut()
            .claim(element)
            .map_err(|error| Exception::throw_type(ctx, &error.to_string()))?;
        self.push_op_checked(ctx, self.push_op(id, SpecOp::Slot(interned, element)))
    }

    fn push_node(&self, component: Component) -> SpecId {
        self.arena.borrow_mut().push(component)
    }

    /// Records an element for a component the bindings build themselves.
    pub(super) fn push_component(&self, component: Component) -> SpecId {
        self.push_node(component)
    }

    /// The description being recorded, for a binding whose node needs a check
    /// the arena is the one holding — a dock area, which may be mounted once.
    pub(super) fn arena_mut(&self) -> std::cell::RefMut<'_, SpecArena> {
        self.arena.borrow_mut()
    }

    fn push_op(&self, id: SpecId, op: SpecOp) -> Result<(), crate::view::spec::SpecError> {
        self.arena.borrow_mut().push_op(id, op)
    }
}

#[cfg(test)]
fn shell_jit_config() -> Result<JitConfig> {
    let builder = JitConfig::builder();

    // Debug builds exercise many short-lived runtimes concurrently. Keep them on
    // the interpreter tier: native compilation currently crashes inside the JIT
    // backend on Linux and Windows under that workload. Release builds retain the
    // production thresholds and continue to tier hot functions up to native code.
    #[cfg(debug_assertions)]
    let builder = builder.call_threshold(u32::MAX).loop_threshold(u32::MAX);

    builder
        .build()
        .map_err(|error| anyhow!("invalid JavaScript JIT configuration: {error}"))
}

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

mod prelude;
#[cfg(test)]
mod tests;

impl ShellRuntime {
    fn install_globals(self: &Rc<Self>) -> Result<()> {
        let runtime = Rc::downgrade(self);
        self.with_js(move |ctx| {
            let globals = ctx.globals();

            // Two tables rather than one list of names: the prelude binds a
            // different prototype method over each, and both close over the
            // index that identifies the style, so that recording one never
            // puts its name on the wire.
            let nullary = rquickjs::Array::new(ctx.clone())?;
            let nullary_indexes = rquickjs::Array::new(ctx.clone())?;
            for (position, (name, index)) in style::nullary_styles().into_iter().enumerate() {
                nullary.set(position, name)?;
                nullary_indexes.set(position, index)?;
            }
            globals.set("__nullaryStyles", nullary)?;
            globals.set("__nullaryStyleIndexes", nullary_indexes)?;

            let parametric = rquickjs::Array::new(ctx.clone())?;
            for (index, name) in style::param_styles().enumerate() {
                parametric.set(index, name)?;
            }
            globals.set("__paramStyles", parametric)?;

            let behaviors = rquickjs::Array::new(ctx.clone())?;
            let mut behavior_count = 0;
            for (index, name) in [
                "on_click",
                "on_link_click",
                "on_selection_change",
                "on_mouse_move",
                "on_window_mouse_move",
                "on_hover",
                "on_key_down",
                "on_key_up",
                "on_modifiers_changed",
                "on_mouse_down",
                "on_mouse_up",
                "on_window_mouse_up",
                "on_mouse_down_out",
                "on_drop",
                "on_scroll_wheel",
                "on_pinch",
                "on_action",
                "key_context",
                "aria_level",
                "keep_mounted",
                "on_item_click",
                "on_item_secondary_click",
                "on_change",
                "token",
                "on_token_click",
                "on_token_hover",
                "on_open_change",
                "on_confirm",
                "on_dismiss",
                "on_step",
                "disabled",
                "selectable",
                "highlight_range",
                "scrollable",
                "raw_html",
                "selected",
                "checked",
                "accessibility_label",
                "tooltip",
                "role",
                "aria_selected",
                "aria_active_descendant",
                "tab_index",
                "tab_stop",
                "href",
                "id",
                "overflow_scroll",
                "overflow_x_scroll",
                "overflow_y_scroll",
                "overflow_scrollbar",
                "overflow_x_scrollbar",
                "overflow_y_scrollbar",
                "viewport_from_layout",
                "controls_right",
                "on_resize",
                "on_size_change",
                "set_position",
                "pressed",
                "start",
                "value",
                "indeterminate",
                "row_count",
                "column_count",
                "open",
                "default_open",
                "overlay_closable",
                "with_item_to_measure_index",
            ]
            .into_iter()
            .enumerate()
            {
                behaviors.set(index, name)?;
                behavior_count = index + 1;
            }
            for descriptor in self.components.descriptors() {
                for method in descriptor.methods() {
                    behaviors.set(behavior_count, method.name())?;
                    behavior_count += 1;
                }
            }
            globals.set("__behaviorNames", behaviors)?;

            constructor(&globals, "__div", runtime.clone(), || Component::Div)?;
            constructor(&globals, "__h_flex", runtime.clone(), || Component::HFlex)?;
            constructor(&globals, "__v_flex", runtime.clone(), || Component::VFlex)?;
            let component_runtime = runtime.clone();
            globals.set(
                "__component",
                Func::from(
                    move |ctx: Ctx<'_>,
                          module: String,
                          name: String,
                          id: String,
                          props: host_modules::Argument|
                          -> JsResult<SpecId> {
                        let props = props.0;
                        if id.is_empty() {
                            return Err(Exception::throw_type(
                                &ctx,
                                "a component needs a non-empty string id",
                            ));
                        }
                        let registry = crate::host::modules::modules();
                        registry
                            .get(&module)
                            .and_then(|found| found.resolve_component(&name))
                            .map_err(|error| Exception::throw_message(&ctx, error.message()))?;
                        Ok(
                            upgrade(&component_runtime, &ctx)?.push_node(Component::Module(
                                crate::view::spec::ModuleComponentSpec {
                                    module: module.into(),
                                    component: name.into(),
                                    id: id.into(),
                                    props,
                                    policy: crate::runtime::scope::policy(),
                                },
                            )),
                        )
                    },
                ),
            )?;
            text_constructor(&globals, "__text", runtime.clone(), Component::Text)?;
            let text_view_runtime = runtime.clone();
            globals.set(
                "__text_view",
                Func::from(
                    move |ctx: Ctx<'_>,
                          id: String,
                          text: String,
                          format: String|
                          -> JsResult<SpecId> {
                        let format = match format.as_str() {
                            "html" => crate::view::spec::TextViewFormat::Html,
                            "markdown" => crate::view::spec::TextViewFormat::Markdown,
                            _ => {
                                return Err(Exception::throw_type(
                                    &ctx,
                                    "TextView format must be html or markdown",
                                ));
                            }
                        };
                        Ok(
                            upgrade(&text_view_runtime, &ctx)?.push_node(Component::TextView(
                                crate::view::spec::TextViewSpec {
                                    id: id.into(),
                                    text: text.into(),
                                    format,
                                    policy: crate::runtime::scope::policy(),
                                },
                            )),
                        )
                    },
                ),
            )?;
            text_constructor(&globals, "__svg", runtime.clone(), Component::Svg)?;
            text_constructor(&globals, "__image", runtime.clone(), Component::Image)?;
            text_constructor(
                &globals,
                "__accordion",
                runtime.clone(),
                Component::Accordion,
            )?;
            constructor(&globals, "__accordion_item", runtime.clone(), || {
                Component::AccordionItem
            })?;
            constructor(&globals, "__accordion_header", runtime.clone(), || {
                Component::AccordionHeader
            })?;
            constructor(&globals, "__accordion_panel", runtime.clone(), || {
                Component::AccordionPanel
            })?;
            text_constructor(
                &globals,
                "__accordion_trigger",
                runtime.clone(),
                Component::AccordionTrigger,
            )?;
            text_constructor(
                &globals,
                "__pagination",
                runtime.clone(),
                Component::Pagination,
            )?;
            globals.set("__pagination_items", Func::from(pagination_items))?;
            constructor(&globals, "__avatar", runtime.clone(), || Component::Avatar)?;
            text_constructor(
                &globals,
                "__avatar_image",
                runtime.clone(),
                Component::AvatarImage,
            )?;
            constructor(&globals, "__avatar_fallback", runtime.clone(), || {
                Component::AvatarFallback
            })?;
            let path_runtime = runtime.clone();
            globals.set(
                "__path",
                Func::from(
                    move |ctx: Ctx<'_>,
                          fill: bool,
                          kind: String,
                          values: Array<'_>,
                          opacity: f64,
                          color_space: String,
                          width: f64|
                          -> JsResult<SpecId> {
                        if !width.is_finite() || width < 0.0 {
                            return Err(Exception::throw_type(
                                &ctx,
                                "path stroke width must be finite and non-negative",
                            ));
                        }
                        if !opacity.is_finite() || opacity < 0.0 {
                            return Err(Exception::throw_type(
                                &ctx,
                                "path background opacity must be finite and non-negative",
                            ));
                        }
                        let value_count =
                            crate::quickjs::host_modules::bridge_array_len(&ctx, &values)?;
                        let mut value_strings = Vec::new();
                        value_strings.try_reserve_exact(value_count).map_err(|_| {
                            Exception::throw_range(&ctx, "path background values are too large")
                        })?;
                        for index in 0..value_count {
                            value_strings.push(values.get::<String>(index)?);
                        }
                        let number = |index: usize, name: &str| -> JsResult<f32> {
                            value_strings
                                .get(index)
                                .and_then(|value| value.parse::<f32>().ok())
                                .filter(|value| value.is_finite())
                                .ok_or_else(|| Exception::throw_type(&ctx, name))
                        };
                        let text = |index: usize, name: &str| -> JsResult<String> {
                            value_strings
                                .get(index)
                                .cloned()
                                .ok_or_else(|| Exception::throw_type(&ctx, name))
                        };
                        let kind = match kind.as_str() {
                            "solid" => crate::view::spec::BackgroundKind::Solid {
                                color: text(0, "solid background needs a color")?,
                            },
                            "linear-gradient" => {
                                crate::view::spec::BackgroundKind::LinearGradient {
                                    angle: number(0, "gradient angle must be finite")?,
                                    from: (
                                        text(1, "gradient needs a from color")?,
                                        number(2, "gradient from percentage must be finite")?,
                                    ),
                                    to: (
                                        text(3, "gradient needs a to color")?,
                                        number(4, "gradient to percentage must be finite")?,
                                    ),
                                    color_space,
                                }
                            }
                            "pattern-slash" => crate::view::spec::BackgroundKind::PatternSlash {
                                color: text(0, "slash pattern needs a color")?,
                                width: number(1, "slash pattern width must be finite")?,
                                interval: number(2, "slash pattern interval must be finite")?,
                            },
                            "checkerboard" => crate::view::spec::BackgroundKind::Checkerboard {
                                color: text(0, "checkerboard needs a color")?,
                                size: number(1, "checkerboard size must be finite")?,
                            },
                            _ => {
                                return Err(Exception::throw_type(&ctx, "unknown Background kind"));
                            }
                        };
                        Ok(upgrade(&path_runtime, &ctx)?.push_node(Component::Path {
                            fill,
                            background: crate::view::spec::BackgroundSpec {
                                kind,
                                opacity: opacity as f32,
                            },
                            stroke_width: width as f32,
                        }))
                    },
                ),
            )?;
            text_constructor(&globals, "__button", runtime.clone(), Component::Button)?;
            text_constructor(&globals, "__link", runtime.clone(), Component::Link)?;
            text_constructor(&globals, "__checkbox", runtime.clone(), Component::Checkbox)?;
            text_constructor(&globals, "__switch", runtime.clone(), Component::Switch)?;
            text_constructor(
                &globals,
                "__scrollbar",
                runtime.clone(),
                Component::Scrollbar,
            )?;
            text_constructor(&globals, "__tabs", runtime.clone(), Component::Tabs)?;
            text_constructor(&globals, "__tab", runtime.clone(), Component::Tab)?;
            text_constructor(&globals, "__progress", runtime.clone(), Component::Progress)?;
            constructor(&globals, "__progress_track", runtime.clone(), || {
                Component::ProgressTrack
            })?;
            constructor(&globals, "__progress_indicator", runtime.clone(), || {
                Component::ProgressIndicator
            })?;
            constructor(&globals, "__fps_monitor", runtime.clone(), || {
                Component::FpsMonitor
            })?;
            text_constructor(&globals, "__radio", runtime.clone(), Component::Radio)?;
            text_constructor(&globals, "__toggle", runtime.clone(), Component::Toggle)?;
            text_constructor(
                &globals,
                "__radio_group",
                runtime.clone(),
                Component::RadioGroup,
            )?;
            text_constructor(
                &globals,
                "__toggle_group",
                runtime.clone(),
                Component::ToggleGroup,
            )?;
            text_constructor(&globals, "__table", runtime.clone(), Component::Table)?;
            text_constructor(
                &globals,
                "__table_header",
                runtime.clone(),
                Component::TableHeader,
            )?;
            text_constructor(
                &globals,
                "__table_body",
                runtime.clone(),
                Component::TableBody,
            )?;
            text_constructor(
                &globals,
                "__table_caption",
                runtime.clone(),
                Component::TableCaption,
            )?;
            indexed_constructor(
                &globals,
                "__table_row",
                runtime.clone(),
                Component::TableRow,
            )?;
            indexed_constructor(
                &globals,
                "__table_head",
                runtime.clone(),
                Component::TableHead,
            )?;
            indexed_constructor(
                &globals,
                "__table_cell",
                runtime.clone(),
                Component::TableCell,
            )?;
            // The axis comes from the constructor, so each one is a closure
            // over the variant rather than a second builder method.
            text_constructor(&globals, "__h_resizable", runtime.clone(), |id| {
                Component::Resizable(id, gpui::Axis::Horizontal)
            })?;
            text_constructor(&globals, "__v_resizable", runtime.clone(), |id| {
                Component::Resizable(id, gpui::Axis::Vertical)
            })?;
            constructor(&globals, "__resizable_panel", runtime.clone(), || {
                Component::ResizablePanel
            })?;
            constructor(&globals, "__collapsible", runtime.clone(), || {
                Component::Collapsible
            })?;
            text_constructor(&globals, "__popover", runtime.clone(), Component::Popover)?;
            text_constructor(
                &globals,
                "__hover_card",
                runtime.clone(),
                Component::HoverCard,
            )?;
            virtual_list_constructor(
                &globals,
                "__v_virtual_list",
                runtime.clone(),
                gpui::Axis::Vertical,
            )?;
            virtual_list_constructor(
                &globals,
                "__h_virtual_list",
                runtime.clone(),
                gpui::Axis::Horizontal,
            )?;
            list_constructor(
                &globals,
                "__list",
                runtime.clone(),
                crate::view::spec::ListKind::Measured,
            )?;
            list_constructor(
                &globals,
                "__uniform_list",
                runtime.clone(),
                crate::view::spec::ListKind::Uniform,
            )?;
            text_constructor(&globals, "__popup", runtime.clone(), Component::Popup)?;
            text_constructor(&globals, "__select", runtime.clone(), Component::Select)?;
            text_constructor(&globals, "__combobox", runtime.clone(), Component::Combobox)?;

            // The one constructor that takes retained state as well as an id.
            // Base's `DatePicker::new` requires the focus handle, so a picker
            // whose handle has already been released is refused where it was
            // written rather than rendered as an unreachable trigger.
            let date_picker_runtime = runtime.clone();
            globals.set(
                "__date_picker",
                Func::from(
                    move |ctx: Ctx<'_>,
                          id: String,
                          handle: crate::runtime::entities::EntityHandle|
                          -> JsResult<SpecId> {
                        let store = upgrade(&date_picker_runtime, &ctx)?;
                        if store.entities().focus(handle).is_none() {
                            return Err(Exception::throw_type(
                                &ctx,
                                "the focus handle given to DatePicker.new(id, focus_handle) has \
                                 been released; a date picker takes the keyboard through that \
                                 handle, so it needs a live one",
                            ));
                        }
                        Ok(store.push_node(Component::DatePicker(id, handle)))
                    },
                ),
            )?;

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

            // A `cx` for code the host is not calling with one in hand: the
            // `View` constructor, and `init` through it. Ambient, so it works
            // wherever a call is running and says so where none is.
            globals.set("__async_cx", Func::from(async_context_object))?;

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

            // Templates. `begin` swaps the description being recorded for a
            // fresh one so the body's ids start at zero, `end` takes it back
            // out, and `abort` puts the interrupted one back when the body
            // threw. Three calls rather than one because the body runs in
            // JavaScript between them.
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

            // Test-only probes for `tests::benchmark`. Each one accepts a
            // prefix of `__apply`'s signature and does nothing with it, so the
            // difference between two of them is the cost of converting the one
            // argument that was added — and the difference between the last one
            // and `__apply` is everything `apply` itself does. There is no way
            // to measure that split from script alone: a crossing that does
            // nothing has to exist for the crossing to be priced.
            #[cfg(test)]
            {
                globals.set("__benchId", Func::from(|_id: u32| {}))?;
                globals.set("__benchName", Func::from(|_id: u32, _name: String| {}))?;
                globals.set(
                    "__benchArgs",
                    Func::from(|_id: u32, _name: String, _args: Arguments| {}),
                )?;
            }

            // Before the prelude, which builds the `window` object over these.
            overlay::install(ctx, &ctx.globals())?;
            window_api::install(ctx)?;

            prelude::install(ctx)?;

            // Registered exports live apart from the built-in module object.
            // Names such as `InputState` exist in both `gpui-base` and
            // `gpui-component`; sharing `__gpui` would make the latter silently
            // replace the former for every module that reads the global table.
            let module: Object = ctx.globals().get("__gpui")?;
            let component_module = Object::new(ctx.clone())?;
            ctx.globals()
                .set("__gpui_components", component_module.clone())?;
            for descriptor in self.components.states() {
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
                                    let store =
                                        runtime.component_states.try_borrow().map_err(|_| {
                                            Exception::throw_type(
                                                &ctx,
                                                "state registry is already borrowed",
                                            )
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
            for (id, descriptor) in self.components.registered() {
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
            host::install(ctx, &module)?;
            host_modules::install(ctx)?;
            theme_api::install(ctx, &module)?;
            entity_api::install(ctx, &module, runtime.clone())?;
            dock_api::install(ctx, &module, runtime.clone())?;
            scheduler::install(ctx, &module)?;
            // Standard Runtime constructors and prototypes must exist before
            // the sandbox freezes built-ins, or they would remain mutable.
            standard::install(ctx)?;
            sandbox::install(ctx)?;

            Ok(())
        })
    }

    /// Adds an element to another element's children.
    fn attach(&self, ctx: &Ctx<'_>, id: SpecId, child: SpecId) -> JsResult<()> {
        // A `resizable_panel()` is not an element anywhere else: base's panel
        // reads its size out of the group's state and panics outright without
        // one. Refused here, where the script can be pointed at the line that
        // did it, rather than at paint time.
        let orphan = {
            let arena = self.arena.borrow();
            let component = |node| {
                arena
                    .node(node)
                    .and_then(crate::view::spec::SpecNode::component)
            };
            matches!(component(child), Some(Component::ResizablePanel))
                && !matches!(component(id), Some(Component::Resizable(..)))
        };
        if orphan {
            return Err(Exception::throw_type(
                ctx,
                "resizable_panel() belongs to an h_resizable() or v_resizable(): its size \
                 and its drag handle are the group's. Use a div() here instead",
            ));
        }
        let attached = self.arena.borrow_mut().attach(id, child);
        self.push_op_checked(ctx, attached)
    }

    /// Records a style method that takes an argument, addressed by index.
    ///
    /// The dispatch `apply` would do for the same call has already happened:
    /// the prelude closed over the position in the parametric table when it
    /// bound the method, so this resolves a name by indexing rather than by
    /// looking a string up.
    fn apply_param_style(
        &self,
        ctx: &Ctx<'_>,
        id: SpecId,
        index: usize,
        value: Option<StyleArgument>,
    ) -> JsResult<()> {
        let name = style::param_style_at(index)
            .ok_or_else(|| Exception::throw_type(ctx, "unknown element method"))?;
        let value = match value {
            Some(StyleArgument::Value(value)) => value,
            // The value is not known yet, so neither is whether it is valid.
            // A placeholder is recorded, the position is noted, and the same
            // `style::apply_param` check runs at instantiation with the real
            // argument in hand — so a bad colour still reports, one call later.
            Some(StyleArgument::Slot(argument)) => {
                let placeholder: SmallVec<[Bridged; 2]> = smallvec::smallvec![Bridged::Nil];
                self.push_op_checked(ctx, self.push_op(id, SpecOp::ParamStyle(name, placeholder)))?;
                return self.record_slot_at_last_op(ctx, id, 0, argument);
            }
            Some(StyleArgument::Handler) => {
                return Err(Exception::throw_type(
                    ctx,
                    &format!("`{name}` does not take a function"),
                ));
            }
            // Said by the same code that says it for every other bound method,
            // so a missing argument reads the same wherever it is missed.
            None => {
                let error = crate::runtime::value::arg(&[], 0, name)
                    .expect_err("argument 0 of an empty list is always missing");
                return Err(Exception::throw_type(ctx, error.message()));
            }
        };

        let args: SmallVec<[Bridged; 2]> = smallvec::smallvec![value];
        // Validate eagerly so a bad argument reports at the call site instead
        // of surfacing during materialize.
        style::apply_param(name, &args, Default::default())
            .map_err(|error| Exception::throw_type(ctx, error.message()))?;
        self.push_op_checked(ctx, self.push_op(id, SpecOp::ParamStyle(name, args)))
    }

    fn apply(&self, ctx: &Ctx<'_>, id: SpecId, method: &str, args: Arguments) -> JsResult<()> {
        // A sentinel among the arguments means this call is being recorded into
        // a template rather than into a description, and the position it landed
        // in is a slot. Checked before the dispatch below because the ordinary
        // path would reject the sentinel as neither a value nor a function.
        if let Some((position, argument)) = args.first_slot() {
            if self.is_registered_component(id) {
                return Err(Exception::throw_type(
                    ctx,
                    &format!(
                        "`{method}` cannot take a template argument yet; registered component methods are validated when their values are recorded"
                    ),
                ));
            }
            return self.apply_slot(ctx, id, method, position, argument);
        }

        let registered_method = self.registered_method_descriptor(id, method);
        // The declarations withhold these from a registered component that does
        // not declare them, so the two lists must agree — see the test below.
        let registered_common_behavior =
            crate::typings::REGISTERED_COMMON_BEHAVIORS.contains(&method);
        let registered_common_slot = matches!(
            method,
            "content"
                | "trigger"
                | "input"
                | "decrement_button"
                | "increment_button"
                | "image"
                | "fallback"
                | "header"
                | "footer"
                | "panel"
        );
        if registered_common_behavior
            && self.is_registered_component(id)
            && registered_method.is_none()
        {
            return Err(Exception::throw_type(ctx, &unknown_method(method)));
        }
        if registered_common_behavior && let Some(descriptor) = registered_method.as_ref() {
            self.arena
                .borrow()
                .check_live(id)
                .map_err(|error| Exception::throw_type(ctx, &error.to_string()))?;
            let mut callback = None;
            self.component_payload_transaction(
                ctx,
                descriptor.name(),
                descriptor.arguments(),
                &args,
                |arguments| {
                    if method == "on_click"
                        && let [ComponentArgument::Callback(id)] = arguments
                    {
                        callback = Some(*id);
                    }
                    descriptor.record(arguments)
                },
            )?;
            if method == "on_click" {
                let callback = callback.ok_or_else(|| {
                    Exception::throw_type(
                        ctx,
                        "on_click descriptor must declare exactly one callback argument",
                    )
                })?;
                return self.push_op_checked(
                    ctx,
                    self.push_op(id, SpecOp::Callback("on_click", callback)),
                );
            }
        }
        if !registered_common_behavior && let Some(descriptor) = registered_method {
            self.arena
                .borrow()
                .check_live(id)
                .map_err(|error| Exception::throw_type(ctx, &error.to_string()))?;
            let payload = self.component_payload_transaction(
                ctx,
                descriptor.name(),
                descriptor.arguments(),
                &args,
                |arguments| descriptor.record(arguments),
            )?;
            return self.push_op_checked(
                ctx,
                self.push_op(
                    id,
                    SpecOp::RegisteredMethod(crate::RecordedComponentMethod::new(
                        descriptor.name(),
                        payload,
                    )),
                ),
            );
        }
        if self.is_registered_component(id)
            && !registered_common_behavior
            && !registered_common_slot
        {
            return Err(Exception::throw_type(ctx, &unknown_method(method)));
        }

        match method {
            "child" => {
                let child = args
                    .first_value()
                    .and_then(|value| value.as_f32().ok())
                    .ok_or_else(|| {
                        Exception::throw_type(ctx, "child(element) expects an element")
                    })? as SpecId;
                self.attach(ctx, id, child)
            }
            "content" | "trigger" | "input" | "decrement_button" | "increment_button" | "image"
            | "fallback" | "header" | "footer" | "panel" => {
                let element = args
                    .first_value()
                    .and_then(|value| value.as_f32().ok())
                    .ok_or_else(|| {
                        Exception::throw_type(ctx, &format!("{method}(element) expects an element"))
                    })? as SpecId;
                self.fill_slot(ctx, id, method, element)
            }
            // The script's own name for an action, plus the handler. It is not
            // a `Callback` op because the name is discovered at run time and a
            // `Callback` holds a `&'static str`; see `SpecOp::ActionCallback`.
            "on_action" => {
                if scope::current_phase() == Some(ScopePhase::Layout)
                    && !self.interactive_inline_layout.get()
                {
                    return Err(Exception::throw_type(
                        ctx,
                        "`on_action` cannot be registered from a virtual list's item \
                         renderer: the rows are rebuilt every frame, so a handler \
                         registered there would pile up for as long as the view stood",
                    ));
                }
                let action = args
                    .first_value()
                    .and_then(|value| value.as_str().ok().map(str::to_owned))
                    .filter(|action| !action.is_empty())
                    .ok_or_else(|| {
                        Exception::throw_type(
                            ctx,
                            "on_action(action, handler) expects the action's name first, \
                             as a non-empty string",
                        )
                    })?;
                let saved = args.handler_at(1).ok_or_else(|| {
                    Exception::throw_type(
                        ctx,
                        "on_action(action, handler) expects a function second",
                    )
                })?;
                let callback = self.callbacks.borrow_mut().push(CallbackEntry {
                    value: saved,
                    view: scope::current_view().map(|view| view.downgrade()),
                    application: scope::current_application_generation(),
                    registered_in: scope::current_generation(),
                });
                self.push_op_checked(
                    ctx,
                    self.push_op(id, SpecOp::ActionCallback(action.into(), callback)),
                )
            }
            // The only two element methods that take an argument *and* a
            // handler. The button is folded into the recorded op name — three
            // fixed names GPUI's own `MouseButton` maps onto — so the op stays
            // the `(&'static str, CallbackId)` pair every other callback uses.
            "on_mouse_down" | "on_mouse_up" | "on_window_mouse_up" => {
                if scope::current_phase() == Some(ScopePhase::Layout)
                    && !self.interactive_inline_layout.get()
                {
                    return Err(Exception::throw_type(
                        ctx,
                        &format!(
                            "`{method}` cannot be registered from a virtual list's item \
                             renderer: the rows are rebuilt every frame, so a handler \
                             registered there would pile up for as long as the view stood"
                        ),
                    ));
                }
                let button = args
                    .first_value()
                    .and_then(|value| value.as_str().ok().map(str::to_owned))
                    .ok_or_else(|| {
                        Exception::throw_type(
                            ctx,
                            &format!(
                                "{method}(button, handler) expects a button first: \
                                 \"left\", \"right\", \"middle\", \"back\" or \"forward\""
                            ),
                        )
                    })?;
                let saved = args.handler_at(1).ok_or_else(|| {
                    Exception::throw_type(
                        ctx,
                        &format!("{method}(button, handler) expects a function second"),
                    )
                })?;
                let name = match (method, button.as_str()) {
                    ("on_mouse_down", "left") => "on_mouse_down_left",
                    ("on_mouse_down", "right") => "on_mouse_down_right",
                    ("on_mouse_down", "middle") => "on_mouse_down_middle",
                    ("on_mouse_up", "left") => "on_mouse_up_left",
                    ("on_mouse_up", "right") => "on_mouse_up_right",
                    ("on_mouse_up", "middle") => "on_mouse_up_middle",
                    ("on_window_mouse_up", "left") => "on_window_mouse_up_left",
                    ("on_window_mouse_up", "right") => "on_window_mouse_up_right",
                    ("on_window_mouse_up", "middle") => "on_window_mouse_up_middle",
                    // HERDR: the mouse's side buttons.
                    ("on_mouse_down", "back") => "on_mouse_down_back",
                    ("on_mouse_down", "forward") => "on_mouse_down_forward",
                    ("on_mouse_up", "back") => "on_mouse_up_back",
                    ("on_mouse_up", "forward") => "on_mouse_up_forward",
                    ("on_window_mouse_up", "back") => "on_window_mouse_up_back",
                    ("on_window_mouse_up", "forward") => "on_window_mouse_up_forward",
                    (_, other) => {
                        return Err(Exception::throw_type(
                            ctx,
                            &format!(
                                "`{other}` is not a mouse button; expected \
                                 \"left\", \"right\", \"middle\", \"back\" or \"forward\""
                            ),
                        ));
                    }
                };
                let callback = self.callbacks.borrow_mut().push(CallbackEntry {
                    value: saved,
                    view: scope::current_view().map(|view| view.downgrade()),
                    application: scope::current_application_generation(),
                    registered_in: scope::current_generation(),
                });
                self.push_op_checked(ctx, self.push_op(id, SpecOp::Callback(name, callback)))
            }
            "on_click"
            | "on_link_click"
            | "on_selection_change"
            | "on_resize"
            | "on_size_change"
            | "on_change"
            | "token"
            | "on_token_click"
            | "on_token_hover"
            | "on_open_change"
            | "on_confirm"
            | "on_dismiss"
            | "on_step"
            | "on_item_click"
            | "on_item_secondary_click"
            | "on_mouse_move"
            | "on_window_mouse_move"
            | "on_hover"
            | "on_key_down"
            | "on_key_up"
            | "on_modifiers_changed"
            | "on_mouse_down_out"
            | "on_drop"
            | "on_scroll_wheel"
            | "on_pinch"
            | "tab_bar"
            | "empty_group"
            | "drop_indicator"
            | "dock" => {
                // A handler registered from inside a virtual list's item
                // renderer has nowhere to live. Callbacks belong to the
                // snapshot that registered them and are retired with it; the
                // snapshot outlives thousands of frames, while the rows are
                // rebuilt on every one — so twenty handlers a frame would
                // accumulate, unreachable and unreleased, for as long as the
                // description stood. Refused where it was written rather than
                // leaked quietly. `on_item_click` on the list is the one
                // handler that covers the rows, and it is registered from
                // `render()` like every other.
                if scope::current_phase() == Some(ScopePhase::Layout)
                    && !self.interactive_inline_layout.get()
                {
                    return Err(Exception::throw_type(
                        ctx,
                        &format!(
                            "`{method}` cannot be registered from a virtual list's item \
                             renderer: the rows are rebuilt every frame, so a handler \
                             registered there would pile up for as long as the view stood. \
                             Use `on_item_click((key, cx) => ...)` or \
                             `on_item_secondary_click((key, event, cx) => ...)` on the list \
                             itself, and read the row out of your own data with the stable key \
                             it gives you"
                        ),
                    ));
                }
                let saved = args.first_handler().ok_or_else(|| {
                    Exception::throw_type(ctx, &format!("{method}(handler) expects a function"))
                })?;
                let callback = self.callbacks.borrow_mut().push(CallbackEntry {
                    value: saved,
                    view: scope::current_view().map(|view| view.downgrade()),
                    application: scope::current_application_generation(),
                    registered_in: scope::current_generation(),
                });
                let name = callback_op_name(method).expect("this arm's own list");
                self.push_op_checked(ctx, self.push_op(id, SpecOp::Callback(name, callback)))
            }
            "disabled"
            | "selectable"
            | "highlight_range"
            | "scrollable"
            | "raw_html"
            | "selected"
            | "checked"
            | "accessibility_label"
            | "tooltip"
            | "role"
            | "aria_selected"
            | "aria_active_descendant"
            | "track_focus"
            | "track_scroll"
            | "with_item_to_measure_index"
            | "content_focus_handle"
            | "key_context"
            | "aria_level"
            | "keep_mounted"
            | "tab_index"
            | "tab_stop"
            | "href"
            | "drag_paths"
            | "id"
            | "overflow_scroll"
            | "overflow_x_scroll"
            | "overflow_y_scroll"
            | "overflow_scrollbar"
            | "overflow_x_scrollbar"
            | "overflow_y_scrollbar"
            | "mode"
            | "scroll_size"
            | "viewport_from_layout"
            | "controls_right"
            | "panel_visible"
            | "panel_size"
            | "size_range"
            | "set_position"
            | "pressed"
            | "start"
            | "value"
            | "indeterminate"
            | "axis"
            | "row_count"
            | "column_count"
            | "open"
            | "default_open"
            | "overlay_closable"
            | "anchor"
            | "frame_budget"
            | "mouse_button"
            | "open_delay"
            | "close_delay"
            | "transition"
            | "spring"
            | "frames"
            | "spin"
            | "loop" => {
                let bridged = args.values(method)?;
                let name = match method {
                    "disabled" => "disabled",
                    "selectable" => "selectable",
                    "highlight_range" => "highlight_range",
                    "scrollable" => "scrollable",
                    "raw_html" => "raw_html",
                    "selected" => "selected",
                    "checked" => "checked",
                    "tooltip" => "tooltip",
                    "role" => "role",
                    "aria_selected" => "aria_selected",
                    "aria_active_descendant" => "aria_active_descendant",
                    "track_focus" => "track_focus",
                    "track_scroll" => "track_scroll",
                    "with_item_to_measure_index" => "with_item_to_measure_index",
                    "content_focus_handle" => "content_focus_handle",
                    "key_context" => "key_context",
                    "aria_level" => "aria_level",
                    "keep_mounted" => "keep_mounted",
                    "tab_index" => "tab_index",
                    "tab_stop" => "tab_stop",
                    "id" => "id",
                    "overflow_scroll" => "overflow_scroll",
                    "overflow_x_scroll" => "overflow_x_scroll",
                    "overflow_y_scroll" => "overflow_y_scroll",
                    "overflow_scrollbar" => "overflow_scrollbar",
                    "overflow_x_scrollbar" => "overflow_x_scrollbar",
                    "overflow_y_scrollbar" => "overflow_y_scrollbar",
                    "mode" => "mode",
                    "scroll_size" => "scroll_size",
                    "viewport_from_layout" => "viewport_from_layout",
                    "controls_right" => "controls_right",
                    "panel_visible" => "panel_visible",
                    "panel_size" => "panel_size",
                    "size_range" => "size_range",
                    "set_position" => "set_position",
                    "pressed" => "pressed",
                    "start" => "start",
                    "value" => "value",
                    "indeterminate" => "indeterminate",
                    "axis" => "axis",
                    "row_count" => "row_count",
                    "column_count" => "column_count",
                    "open" => "open",
                    "default_open" => "default_open",
                    "overlay_closable" => "overlay_closable",
                    "anchor" => "anchor",
                    "frame_budget" => "frame_budget",
                    "mouse_button" => "mouse_button",
                    "open_delay" => "open_delay",
                    "close_delay" => "close_delay",
                    "transition" => "transition",
                    "spring" => "spring",
                    "frames" => "frames",
                    "spin" => "spin",
                    "loop" => "loop",
                    "href" => "href",
                    "drag_paths" => "drag_paths",
                    _ => "accessibility_label",
                };
                if name == "id"
                    && bridged
                        .first()
                        .and_then(|value| value.as_str().ok())
                        .is_none()
                {
                    return Err(Exception::throw_type(
                        ctx,
                        "id(name) expects a string; it is the element's stable identity, so it \
                         must not change between renders",
                    ));
                }
                // Dropping a non-string here would leave an element that
                // looks tooltipped and shows nothing on hover. It is also the
                // one place to say that the element form is not bound yet.
                if name == "tooltip"
                    && bridged
                        .first()
                        .and_then(|value| value.as_str().ok())
                        .is_none()
                {
                    return Err(Exception::throw_type(
                        ctx,
                        "tooltip(text) expects a string; a tooltip built from an element is not \
                         bound yet",
                    ));
                }
                // A bar that silently sits at zero because the percentage
                // arrived as a string is the kind of bug that gets blamed on
                // the layout. Say it at the call site instead.
                if name == "value" && bridged.first().and_then(finite_number).is_none() {
                    return Err(Exception::throw_type(
                        ctx,
                        "value(percent) expects a number between 0 and 100",
                    ));
                }
                if name == "set_position" {
                    let position = bridged.first().and_then(finite_whole_number);
                    let size = bridged.get(1).and_then(finite_whole_number);
                    if !matches!((position, size), (Some(position), Some(size)) if position >= 1.0 && size >= position && size <= usize::MAX as f32)
                    {
                        return Err(Exception::throw_type(
                            ctx,
                            "set_position(position, size) expects whole finite numbers with 1 <= position <= size",
                        ));
                    }
                }
                if name == "size_range" {
                    let Some(min) = bridged.first().and_then(finite_number) else {
                        return Err(Exception::throw_range(
                            ctx,
                            "size_range minimum does not fit the native pixel range",
                        ));
                    };
                    let max = match bridged.get(1) {
                        Some(value) => Some(finite_number(value).ok_or_else(|| {
                            Exception::throw_range(
                                ctx,
                                "size_range maximum does not fit the native pixel range",
                            )
                        })?),
                        None => None,
                    };
                    if max.is_some_and(|max| max < min) {
                        return Err(Exception::throw_range(
                            ctx,
                            "size_range maximum must be greater than or equal to its minimum",
                        ));
                    }
                }
                if matches!(name, "row_count" | "column_count")
                    && !bridged
                        .first()
                        .and_then(finite_whole_number)
                        .is_some_and(|count| count >= 0.0 && count <= usize::MAX as f32)
                {
                    return Err(Exception::throw_type(
                        ctx,
                        &format!("{name}(count) expects a non-negative whole finite number"),
                    ));
                }
                // An unknown role is silence in the accessibility tree, and
                // silence is exactly what `role` was called to prevent. The
                // one filtered variant is named separately, because "unknown
                // role" is not the answer to a script that asked for it.
                if name == "role" {
                    let Some(named) = bridged.first().and_then(|value| value.as_str().ok()) else {
                        return Err(Exception::throw_type(
                            ctx,
                            "role(name) expects a string; see the Role type in gpui-kit.d.ts",
                        ));
                    };
                    if named == crate::materialize::a11y::FILTERED_ROLE {
                        return Err(Exception::throw_type(
                            ctx,
                            "role(\"generic_container\") announces nothing: GPUI filters that \
                             role out of the accessibility tree. Leave the role off instead, \
                             or name the role the element really has",
                        ));
                    }
                    if crate::materialize::a11y::role_from_name(named).is_none() {
                        return Err(Exception::throw_type(
                            ctx,
                            &format!(
                                "unknown accessibility role `{named}`; the names mirror \
                                 gpui::Role in snake_case — see the Role type in gpui-kit.d.ts"
                            ),
                        ));
                    }
                }
                // A tab index of 1.5 is not a position in the tab order; it is
                // a number the script computed wrongly, and rounding it here
                // would put the control somewhere nobody chose.
                if name == "tab_index"
                    && !bridged
                        .first()
                        .and_then(|value| value.as_f32().ok())
                        .is_some_and(|index| index.fract() == 0.0)
                {
                    return Err(Exception::throw_type(
                        ctx,
                        "tab_index(index) expects a whole number",
                    ));
                }
                if name == "href" {
                    let Some(target) = bridged.first().and_then(|value| value.as_str().ok()) else {
                        return Err(Exception::throw_type(ctx, "href(url) expects a string"));
                    };
                    if !is_openable_url(target) {
                        return Err(Exception::throw_type(
                            ctx,
                            "href(url) expects an absolute HTTP(S) URL with a host",
                        ));
                    }
                }
                self.push_op_checked(ctx, self.push_op(id, SpecOp::Method(name, bridged)))
            }
            // A dock command carries no script value: it names a container in
            // the area and what to ask it. That is why a tab can report its
            // click at all — a chrome handler runs once per frame for as long
            // as the dock is on screen, so a callback registered inside one
            // would pile up the way a virtual list's row handlers would.
            "select_tab" | "close_panel" | "toggle_zoom" | "drag_tab" | "drop_tab"
            | "toggle_dock" | "resize_dock" => {
                let bridged = args.values(method)?;
                let name = match method {
                    "select_tab" => "select_tab",
                    "close_panel" => "close_panel",
                    "toggle_zoom" => "toggle_zoom",
                    "drag_tab" => "drag_tab",
                    "drop_tab" => "drop_tab",
                    "toggle_dock" => "toggle_dock",
                    _ => "resize_dock",
                };
                if !bridged
                    .first()
                    .and_then(|value| value.as_f32().ok())
                    .is_some_and(|handle| handle >= 0.0)
                {
                    return Err(Exception::throw_type(
                        ctx,
                        &format!(
                            "{name}(...) expects the group or dock its chrome handler was given as its first argument"
                        ),
                    ));
                }
                self.push_op_checked(ctx, self.push_op(id, SpecOp::Method(name, bridged)))
            }
            "move_to" | "line_to" | "curve_to" | "cubic_bezier_to" | "arc_to" | "close"
            | "dash_array" => {
                let bridged = args.values(method)?;
                let name = match method {
                    "move_to" => "move_to",
                    "line_to" => "line_to",
                    "curve_to" => "curve_to",
                    "cubic_bezier_to" => "cubic_bezier_to",
                    "arc_to" => "arc_to",
                    "close" => "close",
                    _ => "dash_array",
                };
                self.push_op_checked(ctx, self.push_op(id, SpecOp::Method(name, bridged)))
            }
            _ => {
                if let Some(index) = style::nullary_index(method) {
                    return self
                        .push_op_checked(ctx, self.push_op(id, SpecOp::NullaryStyle(index)));
                }
                if let Some(name) = style::param_style_name(method) {
                    let bridged = args.values(name)?;
                    // Validate eagerly so a bad argument reports at the call
                    // site instead of surfacing during materialize.
                    style::apply_param(name, &bridged, Default::default())
                        .map_err(|error| Exception::throw_type(ctx, error.message()))?;
                    return self
                        .push_op_checked(ctx, self.push_op(id, SpecOp::ParamStyle(name, bridged)));
                }
                Err(Exception::throw_type(ctx, &unknown_method(method)))
            }
        }
    }

    fn registered_component_id(&self, id: SpecId) -> Option<crate::ComponentId> {
        let component_id = {
            let arena = self.arena.borrow();
            let Component::Registered(component) = arena.node(id)?.component()? else {
                return None;
            };
            component.id()
        };
        Some(component_id)
    }

    fn warn_deprecated_export(
        &self,
        export: &'static str,
        replacement: &'static str,
        message: &'static str,
    ) {
        if self.warned_deprecated_exports.borrow_mut().insert(export) {
            tracing::warn!(
                "JavaScript component export `{export}` is deprecated; use `{replacement}`. {message}"
            );
        }
    }

    #[cfg(test)]
    pub(crate) fn deprecation_warning_count(&self, export: &str) -> usize {
        usize::from(self.warned_deprecated_exports.borrow().contains(export))
    }

    fn is_registered_component(&self, id: SpecId) -> bool {
        self.registered_component_id(id).is_some()
    }

    fn registered_method_descriptor(
        &self,
        id: SpecId,
        method: &str,
    ) -> Option<crate::MethodDescriptor> {
        let component_id = self.registered_component_id(id)?;
        self.components
            .descriptor(component_id)?
            .methods()
            .iter()
            .find(|descriptor| descriptor.name() == method)
            .cloned()
    }

    fn validate_component_arguments(
        &self,
        ctx: &Ctx<'_>,
        api: &str,
        descriptors: &[ArgumentDescriptor],
        arguments: &Arguments,
    ) -> JsResult<Vec<ComponentArgument>> {
        if arguments.0.len() > descriptors.len() {
            return Err(Exception::throw_type(
                ctx,
                &format!(
                    "{api}(...) expects at most {} argument{}",
                    descriptors.len(),
                    if descriptors.len() == 1 { "" } else { "s" }
                ),
            ));
        }
        descriptors
            .iter()
            .enumerate()
            .map(|(index, descriptor)| {
                let argument = arguments.0.get(index);
                self.validate_component_argument(ctx, api, descriptor, argument)
            })
            .collect()
    }

    fn component_payload_transaction(
        &self,
        ctx: &Ctx<'_>,
        api: &str,
        descriptors: &[ArgumentDescriptor],
        arguments: &Arguments,
        factory: impl FnOnce(&[ComponentArgument]) -> Result<ComponentPayload, String>,
    ) -> JsResult<ComponentPayload> {
        self.flush_component_state_releases();
        let callback_checkpoint = self.callbacks.borrow().checkpoint();
        let result = (|| {
            let arguments = self.validate_component_arguments(ctx, api, descriptors, arguments)?;
            let mut element_ids = Vec::new();
            for argument in &arguments {
                collect_component_elements(argument, &mut element_ids);
            }
            let mut unique = HashSet::with_capacity(element_ids.len());
            if let Some(duplicate) = element_ids
                .iter()
                .copied()
                .find(|element| !unique.insert(*element))
            {
                return Err(Exception::throw_type(
                    ctx,
                    &format!("{api}(...) cannot consume element {duplicate} twice"),
                ));
            }
            let payload =
                factory(&arguments).map_err(|error| Exception::throw_type(ctx, &error))?;
            for element in element_ids {
                self.arena
                    .borrow_mut()
                    .claim(element)
                    .map_err(|error| Exception::throw_type(ctx, &error.to_string()))?;
            }
            Ok(payload)
        })();
        if result.is_err() {
            self.callbacks.borrow_mut().rollback_to(callback_checkpoint);
        }
        self.flush_component_state_releases();
        result
    }

    fn retained_state_transaction(
        &self,
        ctx: &Ctx<'_>,
        descriptor: &crate::StateDescriptor,
        arguments: &Arguments,
    ) -> JsResult<u64> {
        self.flush_component_state_releases();
        let callback_checkpoint = self.callbacks.borrow().checkpoint();
        let result = (|| {
            let arguments = self.validate_component_arguments(
                ctx,
                descriptor.export(),
                descriptor.arguments(),
                arguments,
            )?;
            let state = scope::with_current(|window, cx| {
                descriptor.create(&arguments, window, cx)
            })
            .ok_or_else(|| {
                Exception::throw_type(
                    ctx,
                    "retained component state can only be created during a live Window/App call",
                )
            })?
            .map_err(|error| Exception::throw_type(ctx, &error))?;
            let owner = scope::current_application_generation();
            self.component_states
                .try_borrow_mut()
                .map_err(|_| {
                    Exception::throw_type(ctx, "retained component state is already borrowed")
                })?
                .insert(descriptor.kind(), owner, state)
                .map_err(|error| Exception::throw_range(ctx, &error))
        })();
        if result.is_err() {
            self.callbacks.borrow_mut().rollback_to(callback_checkpoint);
        }
        self.flush_component_state_releases();
        result
    }

    fn validate_component_argument(
        &self,
        ctx: &Ctx<'_>,
        api: &str,
        descriptor: &ArgumentDescriptor,
        argument: Option<&Argument>,
    ) -> JsResult<ComponentArgument> {
        if let ArgumentSchema::Optional(inner) = &descriptor.schema() {
            return match argument {
                None | Some(Argument::Value(Bridged::Nil)) => Ok(ComponentArgument::Optional(None)),
                Some(argument) => self
                    .validate_component_argument_kind(ctx, api, descriptor.name(), inner, argument)
                    .map(|argument| ComponentArgument::Optional(Some(Box::new(argument)))),
            };
        }
        let argument = argument.ok_or_else(|| {
            Exception::throw_type(
                ctx,
                &format!(
                    "{api}({}) expects {}",
                    descriptor.name(),
                    schema_name(descriptor.schema())
                ),
            )
        })?;
        self.validate_component_argument_kind(
            ctx,
            api,
            descriptor.name(),
            descriptor.schema(),
            argument,
        )
    }

    fn validate_component_argument_kind(
        &self,
        ctx: &Ctx<'_>,
        api: &str,
        name: &str,
        schema: &ArgumentSchema,
        argument: &Argument,
    ) -> JsResult<ComponentArgument> {
        let validated = match (schema, argument) {
            (ArgumentSchema::String, Argument::Value(Bridged::Str(value))) => {
                Some(ComponentArgument::String(value.clone()))
            }
            (ArgumentSchema::Number, Argument::Value(Bridged::Number(value)))
                if value.is_finite() =>
            {
                Some(ComponentArgument::Number(*value))
            }
            (ArgumentSchema::Boolean, Argument::Value(Bridged::Bool(value))) => {
                Some(ComponentArgument::Boolean(*value))
            }
            (ArgumentSchema::Element, Argument::Element(id)) => {
                self.arena
                    .borrow()
                    .ensure_claimable(*id)
                    .map_err(|error| Exception::throw_type(ctx, &error.to_string()))?;
                Some(ComponentArgument::Element(*id))
            }
            (ArgumentSchema::Entity(kind), Argument::Entity(handle))
                if self.entities.borrow().kind(*handle) == Some(*kind) =>
            {
                Some(ComponentArgument::Entity {
                    kind,
                    handle: *handle,
                })
            }
            (ArgumentSchema::Entity(kind), Argument::RetainedState { handle, proof }) => {
                let matches = if proof != &self.component_state_proof {
                    false
                } else {
                    self.component_states
                        .try_borrow()
                        .map_err(|_| {
                            Exception::throw_type(
                                ctx,
                                "retained component state is already mutably borrowed",
                            )
                        })?
                        .kind(*handle)
                        == Some(*kind)
                };
                matches.then_some(ComponentArgument::Entity {
                    kind,
                    handle: *handle,
                })
            }
            (ArgumentSchema::Callback(_), Argument::Handler(handler)) => {
                let callback = self.callbacks.borrow_mut().push(CallbackEntry {
                    value: handler.clone(),
                    view: scope::current_view().map(|view| view.downgrade()),
                    application: scope::current_application_generation(),
                    registered_in: scope::current_generation(),
                });
                Some(ComponentArgument::Callback(callback))
            }
            (ArgumentSchema::Enum(values), Argument::Value(Bridged::Str(value)))
                if values.contains(&value.as_str()) =>
            {
                Some(ComponentArgument::Enum(value.clone()))
            }
            (ArgumentSchema::Array(item), Argument::Array(values)) => {
                let mut validated = Vec::with_capacity(values.len());
                for value in values {
                    validated
                        .push(self.validate_component_argument_kind(ctx, api, name, item, value)?);
                }
                Some(ComponentArgument::Array(validated))
            }
            (ArgumentSchema::Optional(inner), value) => Some(ComponentArgument::Optional(Some(
                Box::new(self.validate_component_argument_kind(ctx, api, name, inner, value)?),
            ))),
            _ => None,
        };
        validated.ok_or_else(|| {
            Exception::throw_type(
                ctx,
                &format!("{api}({name}) expects {}", schema_name(schema)),
            )
        })
    }

    fn push_op_checked<E: std::fmt::Display>(
        &self,
        ctx: &Ctx<'_>,
        result: Result<(), E>,
    ) -> JsResult<()> {
        result.map_err(|error| Exception::throw_type(ctx, &error.to_string()))
    }
}

fn finite_number(value: &Bridged) -> Option<f32> {
    value.as_f32().ok().filter(|number| number.is_finite())
}

fn finite_whole_number(value: &Bridged) -> Option<f32> {
    finite_number(value).filter(|number| number.fract() == 0.0)
}

fn constructor(
    globals: &Object<'_>,
    name: &str,
    runtime: Weak<ShellRuntime>,
    build: fn() -> Component,
) -> JsResult<()> {
    globals.set(
        name,
        Func::from(move |ctx: Ctx<'_>| -> JsResult<SpecId> {
            Ok(upgrade(&runtime, &ctx)?.push_node(build()))
        }),
    )
}

fn text_constructor(
    globals: &Object<'_>,
    name: &str,
    runtime: Weak<ShellRuntime>,
    build: fn(String) -> Component,
) -> JsResult<()> {
    globals.set(
        name,
        Func::from(move |ctx: Ctx<'_>, value: String| -> JsResult<SpecId> {
            Ok(upgrade(&runtime, &ctx)?.push_node(build(value)))
        }),
    )
}

/// A constructor whose second argument is a one-based accessibility index.
///
/// `TableRow::new(id, row_index)` and the two cell types take their index in
/// the constructor rather than through a builder, because a cell that does not
/// know its column is not merely unstyled — it announces itself in the wrong
/// place. The script side refuses anything that is not a whole number of at
/// least one, so the cast here cannot quietly floor a fraction into a
/// plausible-looking index.
fn indexed_constructor(
    globals: &Object<'_>,
    name: &str,
    runtime: Weak<ShellRuntime>,
    build: fn(String, usize) -> Component,
) -> JsResult<()> {
    globals.set(
        name,
        Func::from(
            move |ctx: Ctx<'_>, value: String, index: usize| -> JsResult<SpecId> {
                Ok(upgrade(&runtime, &ctx)?.push_node(build(value, index)))
            },
        ),
    )
}

/// How far apart a virtualized list's items are: `number | number[]`.
///
/// Two forms rather than base's one vector, because the length of that vector
/// is also the item count — so mirroring it literally would put one number per
/// row across the language boundary on every script render. A hundred thousand
/// rows of a fixed height is one number here.
enum ItemExtents {
    Uniform(f64),
    PerItem(Vec<f64>),
}

impl<'js> FromJs<'js> for ItemExtents {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        if let Some(uniform) = value.as_number() {
            return Ok(Self::Uniform(uniform));
        }
        let items = value.as_array().ok_or_else(|| {
            Exception::throw_type(ctx, "item_sizes must be a number or an array of numbers")
        })?;
        let length = host_modules::bridge_array_len(ctx, items).map_err(|_| {
            Exception::throw_range(
                ctx,
                &format!(
                    "item_sizes may contain at most {} entries",
                    host_modules::MAX_BRIDGE_ARRAY_ITEMS
                ),
            )
        })?;
        let mut extents = Vec::new();
        extents.try_reserve_exact(length).map_err(|_| {
            Exception::throw_range(ctx, "the item_sizes array could not be allocated")
        })?;
        for extent in items.iter::<f64>() {
            extents.push(extent?);
        }
        Ok(Self::PerItem(extents))
    }
}

/// A script function taken as a constructor argument, saved on the way in.
///
/// Persisted inside `FromJs` for the reason [`Arguments`] gives: a closure
/// cannot unify the `Ctx<'js>` it takes with a borrowed value of the same
/// lifetime, so the crossing happens where both are still one lifetime.
struct ItemRenderer(Persistent<Function<'static>>);

impl<'js> FromJs<'js> for ItemRenderer {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let function = value.as_function().ok_or_else(|| {
            Exception::throw_type(
                ctx,
                "a virtual list needs a render function; it is called with the visible range,                  not once per item",
            )
        })?;
        Ok(Self(Persistent::save(ctx, function.clone())))
    }
}

/// A script function resolving one stable string key from a current index.
struct ItemKeyResolver(Persistent<Function<'static>>);

impl<'js> FromJs<'js> for ItemKeyResolver {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let function = value.as_function().ok_or_else(|| {
            Exception::throw_type(
                ctx,
                "a virtual list needs get_key(index) to return each item's stable string key",
            )
        })?;
        Ok(Self(Persistent::save(ctx, function.clone())))
    }
}

/// The aggregate item count whose native extent vectors one render may own.
///
/// Base wants one `Size` per item and the vector is built here, so a count the
/// script fat-fingered — a byte offset, a timestamp — would be an allocation
/// measured in gigabytes before anything else had a chance to notice. This is
/// shared across every list in the description so several individually valid
/// lists cannot bypass it.
const MAX_VIRTUAL_ITEMS_PER_RENDER: usize = 1_000_000;

/// The guard both lazy-list constructors run before they allocate anything.
///
/// The phase check is why an item renderer cannot build a list: callbacks
/// belong to the snapshot that registered them, and by the time a renderer
/// runs that generation is closed, so a callback pushed there is one no lookup
/// could ever match. The budget claim has to come before the size table,
/// because a count the script fat-fingered is an allocation measured in
/// gigabytes.
fn guard_lazy_list(
    ctx: &Ctx<'_>,
    runtime: &Weak<ShellRuntime>,
    count: usize,
) -> JsResult<Rc<ShellRuntime>> {
    if scope::current_phase() == Some(ScopePhase::Layout) {
        return Err(Exception::throw_type(
            ctx,
            "a list cannot be built from inside another list's item renderer: its own \
             renderer would belong to no render pass and would never be called. Describe \
             the nested list from the view's render() instead",
        ));
    }
    let store = upgrade(runtime, ctx)?;
    if !store
        .arena
        .borrow_mut()
        .claim_virtual_items(count, MAX_VIRTUAL_ITEMS_PER_RENDER)
    {
        return Err(Exception::throw_type(
            ctx,
            &format!(
                "the lists in one render may describe at most \
                 {MAX_VIRTUAL_ITEMS_PER_RENDER} items in total"
            ),
        ));
    }
    Ok(store)
}

/// Files a lazy list's two script functions against the open generation.
fn register_item_callbacks(
    store: &Rc<ShellRuntime>,
    get_key: ItemKeyResolver,
    render: ItemRenderer,
) -> (CallbackId, CallbackId) {
    let entry = |value| {
        store.callbacks.borrow_mut().push(CallbackEntry {
            value,
            view: scope::current_view().map(|view| view.downgrade()),
            application: scope::current_application_generation(),
            registered_in: scope::current_generation(),
        })
    };
    (entry(get_key.0), entry(render.0))
}

/// `v_virtual_list` and `h_virtual_list`.
///
/// The item renderer is registered as an ordinary callback, so it belongs to
/// the snapshot being built and is retired with it. That is also why it cannot
/// be registered from inside another item renderer: by then the generation that
/// would own it has been committed, and a callback pushed with no open
/// generation is one no lookup can ever match.
fn virtual_list_constructor(
    globals: &Object<'_>,
    name: &str,
    runtime: Weak<ShellRuntime>,
    axis: gpui::Axis,
) -> JsResult<()> {
    globals.set(
        name,
        Func::from(
            move |ctx: Ctx<'_>,
                  id: String,
                  count: usize,
                  extents: ItemExtents,
                  get_key: ItemKeyResolver,
                  render: ItemRenderer|
                  -> JsResult<SpecId> {
                let store = guard_lazy_list(&ctx, &runtime, count)?;

                let extent = |value: f64| -> JsResult<gpui::Size<gpui::Pixels>> {
                    if !value.is_finite() || value < 0.0 {
                        return Err(Exception::throw_type(
                            &ctx,
                            "every item size must be a finite, non-negative number of pixels",
                        ));
                    }
                    // Only the extent along the list's own axis is read; the
                    // other is inferred by measuring one item. Writing zero
                    // there says so, rather than inventing a number base would
                    // ignore.
                    let extent = crate::runtime::value::scaled_px(value as f32);
                    Ok(match axis {
                        gpui::Axis::Vertical => gpui::size(gpui::px(0.), extent),
                        gpui::Axis::Horizontal => gpui::size(extent, gpui::px(0.)),
                    })
                };

                let reserve = |values: &mut Vec<gpui::Size<gpui::Pixels>>| {
                    values.try_reserve_exact(count).map_err(|_| {
                        Exception::throw_range(
                            &ctx,
                            "the virtual list's native size table could not be allocated",
                        )
                    })
                };
                let sizes = match extents {
                    ItemExtents::Uniform(value) => {
                        let value = extent(value)?;
                        let mut values = Vec::new();
                        reserve(&mut values)?;
                        values.resize(count, value);
                        values
                    }
                    ItemExtents::PerItem(values) => {
                        if values.len() != count {
                            return Err(Exception::throw_type(
                                &ctx,
                                &format!(
                                    "this list was given {} item sizes for {count} items; pass                                      one number for a uniform extent, or one per item",
                                    values.len()
                                ),
                            ));
                        }
                        let mut extents = Vec::new();
                        reserve(&mut extents)?;
                        for value in values {
                            extents.push(extent(value)?);
                        }
                        extents
                    }
                };

                let (get_key, callback) = register_item_callbacks(&store, get_key, render);
                Ok(store.push_node(Component::VirtualList(Rc::new(
                    crate::view::spec::VirtualListSpec::new(
                        id,
                        axis,
                        Rc::new(sizes),
                        get_key,
                        callback,
                    ),
                ))))
            },
        ),
    )
}

/// `list` and `uniform_list`.
///
/// The same registration as a virtual list's, and confined for the same
/// reasons: the renderer belongs to the snapshot being built, and cannot be
/// registered from inside another list's item renderer. The item budget is
/// claimed too, because `gpui::list` keeps one entry per item whether or not
/// the item is ever drawn.
fn list_constructor(
    globals: &Object<'_>,
    name: &str,
    runtime: Weak<ShellRuntime>,
    kind: crate::view::spec::ListKind,
) -> JsResult<()> {
    globals.set(
        name,
        Func::from(
            move |ctx: Ctx<'_>,
                  id: String,
                  count: usize,
                  get_key: ItemKeyResolver,
                  render: ItemRenderer|
                  -> JsResult<SpecId> {
                let store = guard_lazy_list(&ctx, &runtime, count)?;

                let (get_key, callback) = register_item_callbacks(&store, get_key, render);
                Ok(
                    store.push_node(Component::List(Rc::new(crate::view::spec::ListSpec::new(
                        id, kind, count, get_key, callback,
                    )))),
                )
            },
        ),
    )
}

/// The spec a `render` returned.
///
/// A retained child view counts, the way an `Entity<V>` is itself renderable in
/// GPUI: a view whose whole job is to hold one child should be able to say so
/// by returning it, rather than wrapping it in a container it does not want.
fn element_id(ctx: &Ctx<'_>, value: &Value<'_>) -> JsResult<SpecId> {
    // A string is an element, so a view whose whole output is a word may say so
    // — `render` returns `impl IntoElement` in GPUI, and `&str` implements it.
    if value.as_string().is_some() {
        let make: rquickjs::Function = ctx.globals().get("__text")?;
        return make.call((value.get::<String>()?,));
    }
    let Some(object) = value.as_object() else {
        return Err(Exception::throw_type(
            ctx,
            "render(cx) must return an element, an Entity, or a string",
        ));
    };
    if let Ok(id) = object.get::<_, u32>("__id") {
        return Ok(id as SpecId);
    }
    if object.get::<_, bool>("__entity").unwrap_or(false) {
        let child_view: rquickjs::Function = ctx.globals().get("__child_view")?;
        let handle: u32 = object.get("__handle")?;
        return child_view.call((handle,));
    }
    value
        .as_object()
        .and_then(|object| object.get::<_, u32>("__id").ok())
        .ok_or_else(|| {
            Exception::throw_type(
                ctx,
                "render(cx) must return an element, an Entity, or a string",
            )
        })
}

fn push_component_callback_arguments<'js>(
    ctx: &Ctx<'js>,
    arguments: &mut JsArgs<'js>,
    values: &[ComponentCallbackArgument],
) -> JsResult<()> {
    for value in values {
        arguments.push_arg(callback_argument_to_js(ctx, value)?)?;
    }
    Ok(())
}

const MAX_COMPONENT_DATA_DEPTH: usize = 16;

const MAX_COMPONENT_DATA_NODES: usize = 4096;

const MAX_COMPONENT_DATA_STRING_BYTES: usize = 1024 * 1024;

const MAX_COMPONENT_DATA_OBJECT_KEYS: usize = 1024;

#[derive(Default)]
struct ComponentDataBudget {
    nodes: usize,
    string_bytes: usize,
    keys: usize,
}

struct TemporarySpecArena {
    runtime: Rc<ShellRuntime>,
    outer: Option<SpecArena>,
}

impl TemporarySpecArena {
    fn enter(runtime: &Rc<ShellRuntime>) -> Self {
        let outer = std::mem::take(&mut *runtime.arena.borrow_mut());
        Self {
            runtime: runtime.clone(),
            outer: Some(outer),
        }
    }

    fn finish(mut self) -> SpecArena {
        std::mem::replace(
            &mut *self.runtime.arena.borrow_mut(),
            self.outer.take().expect("temporary arena outer"),
        )
    }
}

impl Drop for TemporarySpecArena {
    fn drop(&mut self) {
        if let Some(outer) = self.outer.take() {
            *self.runtime.arena.borrow_mut() = outer;
        }
    }
}

fn component_data_from_js<'js>(
    ctx: &Ctx<'js>,
    value: Value<'js>,
    depth: usize,
    budget: &mut ComponentDataBudget,
) -> JsResult<ComponentDataValue> {
    if depth > MAX_COMPONENT_DATA_DEPTH {
        return Err(Exception::throw_range(
            ctx,
            "component delegate data is nested too deeply",
        ));
    }
    budget.nodes = budget.nodes.checked_add(1).ok_or_else(|| {
        Exception::throw_range(ctx, "component delegate data contains too many values")
    })?;
    if budget.nodes > MAX_COMPONENT_DATA_NODES {
        return Err(Exception::throw_range(
            ctx,
            "component delegate data contains too many values",
        ));
    }
    if value.is_null() || value.is_undefined() {
        return Ok(ComponentDataValue::Null);
    }
    if let Some(v) = value.as_bool() {
        return Ok(ComponentDataValue::Boolean(v));
    }
    if let Some(v) = value.as_number() {
        if !v.is_finite() {
            return Err(Exception::throw_type(
                ctx,
                "component delegate numbers must be finite",
            ));
        }
        return Ok(ComponentDataValue::Number(v));
    }
    if let Some(v) = value.as_string() {
        let v = v.to_string()?;
        budget.string_bytes = budget.string_bytes.saturating_add(v.len());
        if budget.string_bytes > MAX_COMPONENT_DATA_STRING_BYTES {
            return Err(Exception::throw_range(
                ctx,
                "component delegate strings exceed the byte limit",
            ));
        }
        return Ok(ComponentDataValue::String(v));
    }
    if value.as_function().is_some() {
        return Err(Exception::throw_type(
            ctx,
            "component delegate data cannot contain functions",
        ));
    }
    if value.is_promise() {
        return Err(Exception::throw_type(
            ctx,
            "component delegate data cannot contain promises",
        ));
    }
    if let Some(array) = value.as_array() {
        let len = host_modules::bridge_array_len(ctx, array)?;
        let mut out = Vec::new();
        out.try_reserve_exact(len)
            .map_err(|_| Exception::throw_range(ctx, "component delegate array is too large"))?;
        for ix in 0..len {
            out.push(component_data_from_js(
                ctx,
                array.get(ix)?,
                depth + 1,
                budget,
            )?);
        }
        return Ok(ComponentDataValue::Array(out));
    }
    if let Some(object) = value.as_object() {
        let object_constructor: Object = ctx.globals().get("Object")?;
        let get_prototype: Function = object_constructor.get("getPrototypeOf")?;
        let prototype: Value = get_prototype.call((object.clone(),))?;
        let ordinary_prototype: Value = object_constructor.get("prototype")?;
        if !prototype.is_null() && prototype != ordinary_prototype {
            return Err(Exception::throw_type(
                ctx,
                "component delegate objects must have Object.prototype or null prototype",
            ));
        }
        let get_symbols: Function = object_constructor.get("getOwnPropertySymbols")?;
        let symbols: Array = get_symbols.call((object.clone(),))?;
        if host_modules::bridge_array_len(ctx, &symbols)? != 0 {
            return Err(Exception::throw_type(
                ctx,
                "component delegate objects cannot contain symbol keys",
            ));
        }
        let get_descriptors: Function = object_constructor.get("getOwnPropertyDescriptors")?;
        let descriptors: Object = get_descriptors.call((object.clone(),))?;
        let mut out = Vec::new();
        for key in object.keys::<String>() {
            budget.keys += 1;
            if budget.keys > MAX_COMPONENT_DATA_OBJECT_KEYS {
                return Err(Exception::throw_range(
                    ctx,
                    "component delegate objects contain too many keys",
                ));
            }
            let key = key?;
            budget.string_bytes = budget.string_bytes.saturating_add(key.len());
            if budget.string_bytes > MAX_COMPONENT_DATA_STRING_BYTES {
                return Err(Exception::throw_range(
                    ctx,
                    "component delegate strings exceed the byte limit",
                ));
            }
            let descriptor: Object = descriptors.get(key.as_str())?;
            let getter: Value = descriptor.get("get")?;
            let setter: Value = descriptor.get("set")?;
            if !getter.is_undefined() || !setter.is_undefined() {
                return Err(Exception::throw_type(
                    ctx,
                    "component delegate objects cannot contain accessors",
                ));
            }
            if matches!(key.as_str(), "__id" | "__handle" | "__componentStateHandle") {
                return Err(Exception::throw_type(
                    ctx,
                    "component delegate data cannot contain shell handles or elements",
                ));
            }
            let value: Value = descriptor.get("value")?;
            out.push((key, component_data_from_js(ctx, value, depth + 1, budget)?));
        }
        return Ok(ComponentDataValue::Object(out));
    }
    Err(Exception::throw_type(
        ctx,
        "component delegate callbacks may return only plain data",
    ))
}

fn component_data_into_js<'js>(ctx: &Ctx<'js>, value: &ComponentDataValue) -> JsResult<Value<'js>> {
    Ok(match value {
        ComponentDataValue::Null => Value::new_null(ctx.clone()),
        ComponentDataValue::Boolean(value) => Value::new_bool(ctx.clone(), *value),
        ComponentDataValue::Number(value) => Value::new_number(ctx.clone(), *value),
        ComponentDataValue::String(value) => {
            rquickjs::String::from_str(ctx.clone(), value)?.into_value()
        }
        ComponentDataValue::Array(values) => {
            let array = Array::new(ctx.clone())?;
            for (index, value) in values.iter().enumerate() {
                array.set(index, component_data_into_js(ctx, value)?)?;
            }
            array.into_value()
        }
        ComponentDataValue::Object(fields) => {
            let object = Object::new(ctx.clone())?;
            object.set_prototype(None)?;
            for (key, value) in fields {
                object.prop(
                    key.as_str(),
                    rquickjs::object::Property::from(component_data_into_js(ctx, value)?)
                        .writable()
                        .enumerable()
                        .configurable(),
                )?;
            }
            object.into_value()
        }
    })
}

/// How a `cx` reaches the host call it speaks for.
///
/// GPUI draws this line with the borrow checker: `App` and `Context<T>` are
/// borrows that cannot outlive their call, and `AsyncApp` is the one flavor you
/// may hold across an `await`. A script has no borrow checker, so the same line
/// is drawn at run time — and it is the *only* difference between the two
/// kinds of `cx`. Every member gates on [`ContextBinding::check`] and then does
/// the same ambient work, so the two cannot drift apart.
#[derive(Clone)]
pub(crate) enum ContextBinding {
    /// One host call, named by its generation. Refuses once that call has
    /// returned, which is what catches a `cx` stashed in a closure and used
    /// from a later frame.
    Call(u64),
    /// Whichever host call is running now. Survives an `await`, because it
    /// names no frame that could go stale — the mirror of GPUI's `AsyncApp`.
    Ambient,
    /// A task's or timer handler's `cx`: ambient, but it belongs to the view
    /// that owns the task. A promise settled by another view resumes the task
    /// inside that view's call, so "the running view" is the wrong answer
    /// there. It refuses once its build is replaced or closed, which is what
    /// ends a replaced build's loop on its next `cx` use. Not on `cancel()`: a
    /// timer that stops itself still redraws on its way out.
    Task(Rc<TaskBinding>),
}

pub(crate) struct TaskBinding {
    pub(crate) owner: Option<WeakEntity<ScriptView>>,
    pub(crate) application: Option<std::rc::Weak<ApplicationGeneration>>,
}

impl TaskBinding {
    fn ended(&self) -> bool {
        self.application
            .as_ref()
            .is_some_and(|generation| generation.upgrade().is_none_or(|g| !g.is_active()))
    }

    /// The view a bare `cx.notify()` redraws: the owner; the running view only
    /// for a task that never had one (`owner: null`, module top level).
    fn view(&self) -> Option<Entity<ScriptView>> {
        match &self.owner {
            Some(owner) => owner.upgrade(),
            None => scope::current_view(),
        }
    }
}

impl ContextBinding {
    /// Refuses a `cx` that cannot speak for a live call, before any member acts.
    fn check(&self, ctx: &Ctx<'_>) -> JsResult<()> {
        self.with_app(ctx, |_| ())
    }

    /// The `App` of the call this `cx` speaks for.
    fn with_app<R>(&self, ctx: &Ctx<'_>, body: impl FnOnce(&mut App) -> R) -> JsResult<R> {
        match self {
            Self::Call(generation) => scope::with_context(*generation, |_, app| body(app))
                .map_err(|error| Exception::throw_type(ctx, &error.to_string())),
            Self::Task(task) if task.ended() => Err(Exception::throw_type(
                ctx,
                "this cx belongs to a build of the script that was reloaded or closed; its \
                 tasks have to stop",
            )),
            Self::Ambient | Self::Task(_) => scope::with_current_app(body).ok_or_else(|| {
                Exception::throw_type(
                    ctx,
                    "this cx has no host call to speak for. An async cx works inside the task \
                     that owns it — from a handler the scheduler resumed — not from a bare \
                     promise callback or after the task was cancelled.",
                )
            }),
        }
    }
}

/// `pagination_items(current, total, visible)`.
///
/// A plain calculation rather than a component: what it answers is which page
/// numbers to draw and where the gaps fall, and the buttons themselves are the
/// script's. Legal from `render`, because that is where a script builds them.
fn pagination_items<'js>(
    ctx: Ctx<'js>,
    current_page: f64,
    total_pages: f64,
    visible_pages: f64,
) -> JsResult<Array<'js>> {
    let clamp = |value: f64| -> JsResult<usize> {
        if !value.is_finite() || value < 0.0 {
            return Err(Exception::throw_type(
                &ctx,
                "pagination_items(current_page, total_pages, visible_pages?) expects \
                 non-negative numbers",
            ));
        }
        Ok(value as usize)
    };
    let items = gpui_base::PaginationState::new(clamp(current_page)?, clamp(total_pages)?)
        .visible_pages(clamp(visible_pages)?)
        .items();

    let out = Array::new(ctx.clone())?;
    for (index, item) in items.into_iter().enumerate() {
        let object = Object::new(ctx.clone())?;
        match item {
            gpui_base::PaginationItem::Page(page) => object.set("page", page as u32)?,
            // Base's range is half-open; a script showing "pages 4–8" wants
            // the last page the gap covers, not the one after it.
            gpui_base::PaginationItem::Ellipsis(range) => {
                let bounds = Array::new(ctx.clone())?;
                bounds.set(0, range.start as u32)?;
                bounds.set(1, range.end.saturating_sub(1) as u32)?;
                object.set("ellipsis", bounds)?;
            }
        }
        out.set(index, object)?;
    }
    Ok(out)
}

/// One chord, spelled the same way on every platform.
///
/// Not `Keystroke::unparse`, and the difference is the whole point of this
/// function. GPUI spells the platform modifier for the platform it was built
/// for — `cmd-` on macOS, `super-` on Linux, `win-` on Windows — which is right
/// for a keymap a person reads and wrong for a string a program compares.
/// A script is one file running on all three, so
///
/// ```js
/// if (event.keystroke === "cmd-s") this.save();
/// ```
///
/// would work on macOS and silently do nothing everywhere else. That failure
/// is invisible in review and invisible in a test suite that runs on one
/// platform.
///
/// `cmd` is the spelling because the other side of this API already accepts it
/// everywhere: `Keystroke::parse`, which `cx.bind_keys` goes through, takes
/// `cmd`, `super` and `win` on every platform. Picking the one that parses
/// everywhere makes a binding and the event it produces agree by construction.
///
/// The modifier order is GPUI's own, so a chord that round-trips through
/// `parse` comes back identical.
fn script_keystroke(keystroke: &gpui::Keystroke) -> String {
    let mut out = String::new();
    if keystroke.modifiers.function {
        out.push_str("fn-");
    }
    if keystroke.modifiers.control {
        out.push_str("ctrl-");
    }
    if keystroke.modifiers.alt {
        out.push_str("alt-");
    }
    if keystroke.modifiers.platform {
        out.push_str("cmd-");
    }
    if keystroke.modifiers.shift {
        out.push_str("shift-");
    }
    out.push_str(&keystroke.key);
    out
}

/// Implements `globalThis.__async_cx()` for any active JS lifetime.
fn async_context_object<'js>(ctx: Ctx<'js>) -> JsResult<Object<'js>> {
    context_object(&ctx, ContextBinding::Ambient)
}

/// The script-side `cx`.
///
/// It carries no state a script can reach — only the binding above, closed over
/// by the members — so `Object.keys(cx)` still shows nothing but methods and a
/// generation cannot be forged.
fn context_object<'js>(ctx: &Ctx<'js>, binding: ContextBinding) -> JsResult<Object<'js>> {
    let object = Object::new(ctx.clone())?;

    let module: Object = ctx.globals().get("__gpui")?;
    let members: Function = module.get("__context_members")?;
    let check = Func::from({
        let binding = binding.clone();
        move |ctx: Ctx<'_>| -> JsResult<()> { binding.check(&ctx) }
    });
    let members: Object = members.call((check,))?;
    for name in members.keys::<String>() {
        let name = name?;
        let member: Value = members.get(&name as &str)?;
        object.set(name, member)?;
    }
    let notify_binding = binding.clone();
    let stop_binding = binding.clone();
    object.set(
        "notify",
        Func::from(
            move |ctx: Ctx<'_>, target: Opt<Value<'_>>| -> JsResult<()> {
                let binding = &notify_binding;
                let phase = scope::current_phase();
                if !phase.is_some_and(ScopePhase::allows_notify) {
                    let api = if target.0.as_ref().is_some_and(|value| !value.is_undefined()) {
                        "cx.notify(entity)"
                    } else {
                        "cx.notify()"
                    };
                    return Err(Exception::throw_type(
                        &ctx,
                        &format!(
                            "{api} is not allowed during the `{}` phase; \
                         request a re-render from an event handler instead",
                            phase.map(ScopePhase::as_str).unwrap_or("none")
                        ),
                    ));
                }

                let current = match binding {
                    ContextBinding::Task(task) => task.view(),
                    _ => scope::current_view(),
                };
                let target = match target.0 {
                    None => None,
                    Some(value) if value.is_undefined() => None,
                    Some(value) => {
                        let object = value.as_object().ok_or_else(|| {
                            Exception::throw_type(&ctx, "cx.notify(entity) expects an Entity")
                        })?;
                        let branded = object.get::<_, bool>("__entity").unwrap_or(false);
                        let token = object.get::<_, u32>("__handle").map_err(|_| {
                            Exception::throw_type(&ctx, "cx.notify(entity) expects an Entity")
                        })?;
                        if !branded {
                            return Err(Exception::throw_type(
                                &ctx,
                                "cx.notify(entity) expects an Entity",
                            ));
                        }
                        Some(token)
                    }
                };
                let notify_ctx = ctx.clone();
                binding.with_app(&ctx, move |app| -> JsResult<()> {
                    let view = match target {
                        None => current,
                        Some(token) => {
                            let current = current.as_ref().ok_or_else(|| {
                                Exception::throw_type(
                                    &notify_ctx,
                                    "cx.notify(entity) requires a current script view",
                                )
                            })?;
                            let runtime = { current.read(app).runtime() };
                            runtime.queue_nested_mutation(&notify_ctx, token, Mutation::Notify)?;
                            None
                        }
                    };
                    if let Some(view) = view {
                        // Two halves, and both matter. Invalidating says the script
                        // description may have moved, which is the only thing that
                        // lets the next frame enter the VM; notifying hands the
                        // scheduling and coalescing of that frame back to GPUI.
                        view.update(app, |view, cx| view.refresh(cx));
                    }
                    Ok(())
                })?
            },
        ),
    )?;

    // GPUI dispatches an event to every handler on the path unless one of them
    // says otherwise, so a script that puts a handler on a row inside a list
    // hears both. These are the two halves of `App`'s own answer to that, under
    // their own names — the mirror is exact, so what a script learns here is
    // what GPUI documents.
    object.set(
        "stop_propagation",
        Func::from(move |ctx: Ctx<'_>| -> JsResult<()> {
            stop_binding.with_app(&ctx, |app| app.stop_propagation())
        }),
    )?;
    object.set(
        "propagate",
        Func::from(move |ctx: Ctx<'_>| -> JsResult<()> {
            binding.with_app(&ctx, |app| app.propagate())
        }),
    )?;

    object.set(
        "phase",
        Func::from(|| {
            scope::current_phase()
                .map(ScopePhase::as_str)
                .unwrap_or("none")
                .to_owned()
        }),
    )?;

    Ok(object)
}

/// One converted argument.
///
/// A JS closure cannot unify the `Ctx<'js>` lifetime with a `Vec<Value<'js>>`
/// parameter, so conversion happens inside `FromJs`, where both lifetimes are
/// still the same one. Handlers become `Persistent` here for the same reason.
enum Argument {
    Value(Bridged),
    Handler(Persistent<Function<'static>>),
    Element(SpecId),
    Entity(EntityHandle),
    RetainedState {
        handle: u64,
        proof: String,
    },
    Array(Vec<Argument>),
    /// A template's sentinel: this position is filled per call rather than now.
    /// Only reachable while a template body is being discovered, because
    /// nothing else hands one out.
    Slot(u16),
}

enum EventArguments<'a> {
    Scalar(&'a [ComponentCallbackArgument]),
    Data(&'a [ComponentDataValue]),
}

impl EventArguments<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Scalar(values) => values.len(),
            Self::Data(values) => values.len(),
        }
    }
}

struct PlainDataArguments(Vec<ComponentDataValue>);

impl<'js> FromJs<'js> for PlainDataArguments {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        match component_data_from_js(ctx, value, 0, &mut ComponentDataBudget::default())? {
            ComponentDataValue::Array(values) => Ok(Self(values)),
            _ => Err(Exception::throw_type(
                ctx,
                "state operation expects an argument array",
            )),
        }
    }
}

struct DataResult(ComponentDataValue);

impl<'js> rquickjs::IntoJs<'js> for DataResult {
    fn into_js(self, ctx: &Ctx<'js>) -> JsResult<Value<'js>> {
        component_data_into_js(ctx, &self.0)
    }
}

fn state_operation_error(ctx: &Ctx<'_>, error: anyhow::Error) -> rquickjs::Error {
    if let Some(token) = error.downcast_ref::<gpui_base::input::InlineTokenError>()
        && let Ok(exception) = Exception::from_message(ctx.clone(), &token.to_string())
    {
        let _ = exception.as_object().set("code", format!("{token:?}"));
        return exception.throw();
    }
    Exception::throw_type(ctx, &error.to_string())
}

struct Arguments(SmallVec<[Argument; 2]>);

/// The single argument of a parametric style method.
///
/// Separate from [`Argument`] only because it arrives without an array around
/// it: a style takes one value, and building a JavaScript array to carry it was
/// measurable in the description pass. A function is carried as a marker rather
/// than saved, because no style takes one and the only thing left to do with it
/// is name the method that was handed one.
enum StyleArgument {
    Value(Bridged),
    Handler,
    /// A template's sentinel. See [`Argument::Slot`].
    Slot(u16),
}

impl<'js> FromJs<'js> for StyleArgument {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        if value.as_function().is_some() {
            return Ok(Self::Handler);
        }
        if let Some(slot) = slot_index(&value) {
            return Ok(Self::Slot(slot));
        }
        Ok(Self::Value(bridge(ctx, &value)?))
    }
}

/// The template parameter a value stands for, if it is a sentinel.
///
/// Costs one tag check for the values a description is actually made of — a
/// string, a number, a boolean — because only an object can carry the marker.
/// The property lookup happens for objects, which reach a builder call rarely
/// and reached one as an error before templates existed.
fn slot_index(value: &Value<'_>) -> Option<u16> {
    let object = value.as_object()?;
    let index: Option<f64> = object.get(template::SENTINEL).ok()?;
    let index = index?;
    (index.is_finite() && index >= 0.0 && index <= f64::from(u16::MAX)).then_some(index as u16)
}

/// Converts one non-function script value.
///
/// The one place the four bridged cases are named, so that [`Arguments`] and
/// [`StyleArgument`] cannot come to disagree about what a script value is.
fn bridge(ctx: &Ctx<'_>, value: &Value<'_>) -> JsResult<Bridged> {
    Ok(if value.is_null() || value.is_undefined() {
        Bridged::Nil
    } else if let Some(flag) = value.as_bool() {
        Bridged::Bool(flag)
    } else if let Some(number) = value.as_number() {
        Bridged::Number(number)
    } else if let Some(text) = value.as_string() {
        Bridged::Str(text.to_string()?)
    } else {
        return Err(Exception::throw_type(
            ctx,
            "unsupported argument type; expected null, boolean, number, string or function",
        ));
    })
}

impl Arguments {
    fn values(&self, method: &str) -> JsResult<SmallVec<[Bridged; 2]>> {
        self.0
            .iter()
            .map(|argument| match argument {
                Argument::Value(value) => Ok(value.clone()),
                Argument::Handler(_) => Err(JsError::new_from_js_message(
                    "function",
                    "value",
                    format!("`{method}` does not take a function"),
                )),
                Argument::Slot(_) => Err(JsError::new_from_js_message(
                    "template argument",
                    "value",
                    format!(
                        "`{method}` cannot take a template argument yet; a template fills text \
                         children, style arguments and handlers. Compute the value where the \
                         template is called and pass the result"
                    ),
                )),
                Argument::Element(_)
                | Argument::Entity(_)
                | Argument::RetainedState { .. }
                | Argument::Array(_) => Err(JsError::new_from_js_message(
                    "object",
                    "value",
                    format!("`{method}` does not take an object or array"),
                )),
            })
            .collect()
    }

    /// The first sentinel among these arguments, and which parameter it stands
    /// for.
    fn first_slot(&self) -> Option<(usize, u16)> {
        self.0
            .iter()
            .enumerate()
            .find_map(|(index, argument)| match argument {
                Argument::Slot(slot) => Some((index, *slot)),
                _ => None,
            })
    }

    fn first_value(&self) -> Option<&Bridged> {
        match self.0.first() {
            Some(Argument::Value(value)) => Some(value),
            _ => None,
        }
    }

    fn first_handler(&self) -> Option<Persistent<Function<'static>>> {
        self.handler_at(0)
    }

    /// The handler at one position, for the two methods that take an argument
    /// before it.
    fn handler_at(&self, index: usize) -> Option<Persistent<Function<'static>>> {
        match self.0.get(index) {
            Some(Argument::Handler(handler)) => Some(handler.clone()),
            _ => None,
        }
    }
}

impl<'js> FromJs<'js> for Arguments {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let array = value
            .into_array()
            .ok_or_else(|| Exception::throw_type(ctx, "expected an argument list"))?;

        let length = host_modules::bridge_array_len(ctx, &array)?;
        let mut converted = SmallVec::with_capacity(length);
        let mut budget = ComponentArgumentBudget::default();
        for index in 0..length {
            converted.push(component_argument_from_js(
                ctx,
                array.get(index)?,
                0,
                &mut budget,
            )?);
        }

        Ok(Self(converted))
    }
}

const MAX_COMPONENT_ARGUMENT_DEPTH: usize = 32;

const MAX_COMPONENT_ARGUMENT_NODES: usize = 10_000;

#[derive(Default)]
struct ComponentArgumentBudget {
    nodes: usize,
}

fn component_argument_from_js<'js>(
    ctx: &Ctx<'js>,
    value: Value<'js>,
    depth: usize,
    budget: &mut ComponentArgumentBudget,
) -> JsResult<Argument> {
    if depth > MAX_COMPONENT_ARGUMENT_DEPTH {
        return Err(Exception::throw_range(
            ctx,
            "component arguments are nested too deeply",
        ));
    }
    budget.nodes = budget.nodes.checked_add(1).ok_or_else(|| {
        Exception::throw_range(ctx, "component arguments contain too many nested values")
    })?;
    if budget.nodes > MAX_COMPONENT_ARGUMENT_NODES {
        return Err(Exception::throw_range(
            ctx,
            "component arguments contain too many nested values",
        ));
    }
    if let Some(handler) = value.as_function() {
        return Ok(Argument::Handler(Persistent::save(ctx, handler.clone())));
    }
    if let Some(slot) = slot_index(&value) {
        return Ok(Argument::Slot(slot));
    }
    if let Some(array) = value.as_array() {
        let length = host_modules::bridge_array_len(ctx, array)?;
        let mut converted = Vec::with_capacity(length);
        for index in 0..length {
            converted.push(component_argument_from_js(
                ctx,
                array.get(index)?,
                depth + 1,
                budget,
            )?);
        }
        return Ok(Argument::Array(converted));
    }
    if let Some(object) = value.as_object() {
        if let Ok(id) = object.get::<_, u32>("__id") {
            return Ok(Argument::Element(id));
        }
        if let Ok(handle) = object.get::<_, u64>("__handle") {
            return Ok(Argument::Entity(handle));
        }
        if let (Ok(handle), Ok(proof)) = (
            object.get::<_, u64>("__componentStateHandle"),
            object.get::<_, String>("__componentStateProof"),
        ) {
            return Ok(Argument::RetainedState { handle, proof });
        }
    }
    Ok(Argument::Value(bridge(ctx, &value)?))
}

/// One callback argument as a JavaScript value.
fn callback_argument_to_js<'js>(
    ctx: &Ctx<'js>,
    argument: &ComponentCallbackArgument,
) -> JsResult<Value<'js>> {
    use rquickjs::IntoJs as _;

    match argument {
        ComponentCallbackArgument::String(value) => value.clone().into_js(ctx),
        ComponentCallbackArgument::Number(value) => (*value).into_js(ctx),
        ComponentCallbackArgument::Boolean(value) => (*value).into_js(ctx),
        ComponentCallbackArgument::Array(values) => {
            let array = Array::new(ctx.clone())?;
            for (index, value) in values.iter().enumerate() {
                array.set(index, callback_argument_to_js(ctx, value)?)?;
            }
            array.into_js(ctx)
        }
    }
}

fn schema_name(schema: &ArgumentSchema) -> String {
    match schema {
        ArgumentSchema::String => "a string".into(),
        ArgumentSchema::Number => "a finite number".into(),
        ArgumentSchema::Boolean => "a boolean".into(),
        ArgumentSchema::Element => "an Element".into(),
        ArgumentSchema::Entity(kind) => format!("a {kind} entity"),
        ArgumentSchema::Callback(_) => "a function".into(),
        ArgumentSchema::Enum(values) => values
            .iter()
            .map(|value| format!("`{value}`"))
            .collect::<Vec<_>>()
            .join(", "),
        ArgumentSchema::Array(item) => format!("an array of {}", schema_name(item)),
        ArgumentSchema::Optional(item) => format!("an optional {}", schema_name(item)),
    }
}

fn collect_component_elements(argument: &ComponentArgument, elements: &mut Vec<SpecId>) {
    match argument {
        ComponentArgument::Element(element) => elements.push(*element),
        ComponentArgument::Array(arguments) => {
            for argument in arguments {
                collect_component_elements(argument, elements);
            }
        }
        ComponentArgument::Optional(Some(argument)) => {
            collect_component_elements(argument, elements);
        }
        ComponentArgument::String(_)
        | ComponentArgument::Number(_)
        | ComponentArgument::Boolean(_)
        | ComponentArgument::Entity { .. }
        | ComponentArgument::Callback(_)
        | ComponentArgument::Enum(_)
        | ComponentArgument::Optional(None) => {}
    }
}

fn template_owner_binding(
    runtime: Weak<ShellRuntime>,
) -> impl for<'js> Fn(Ctx<'js>) -> JsResult<Function<'js>> {
    move |ctx| {
        let owner = scope::current_application_generation();
        let runtime = runtime.clone();
        Function::new(ctx, move |ctx: Ctx<'_>, arity: usize| {
            upgrade(&runtime, &ctx)?.begin_template(&ctx, arity, owner.clone())
        })
    }
}

/// Binds `__template_instantiate`, which is the one global taking live script
/// values alongside its `Ctx`.
///
/// A closure would give the two elided lifetimes no reason to be the same one,
/// and `Value<'js>` is invariant — so the binding is built by a function that
/// names the lifetime once and quantifies over it.
fn instantiate_template_binding(
    runtime: Weak<ShellRuntime>,
) -> impl for<'js> Fn(Ctx<'js>, u32, Vec<rquickjs::Value<'js>>) -> JsResult<SpecId> {
    move |ctx, id, arguments| {
        let runtime = upgrade(&runtime, &ctx)?;
        runtime.instantiate_template(&ctx, id, arguments)
    }
}

/// The recorded op name for a method that takes one handler and nothing else.
///
/// The list the `apply` arm matches on, in a form the template path can reach
/// too: a slot in a handler position has to record the same `SpecOp::Callback`
/// name the ordinary path would, and two copies of this list would drift.
fn callback_op_name(method: &str) -> Option<&'static str> {
    Some(match method {
        "on_click" => "on_click",
        "on_link_click" => "on_link_click",
        "on_selection_change" => "on_selection_change",
        "on_mouse_move" => "on_mouse_move",
        "on_window_mouse_move" => "on_window_mouse_move",
        "on_hover" => "on_hover",
        "on_key_down" => "on_key_down",
        "on_key_up" => "on_key_up",
        "on_modifiers_changed" => "on_modifiers_changed",
        "on_mouse_down_out" => "on_mouse_down_out",
        "on_drop" => "on_drop",
        "on_scroll_wheel" => "on_scroll_wheel",
        "on_pinch" => "on_pinch",
        "on_item_click" => "on_item_click",
        "on_item_secondary_click" => "on_item_secondary_click",
        "on_resize" => "on_resize",
        "on_size_change" => "on_size_change",
        "tab_bar" => "tab_bar",
        "empty_group" => "empty_group",
        "drop_indicator" => "drop_indicator",
        "dock" => "dock",
        "on_change" => "on_change",
        "token" => "token",
        "on_token_click" => "on_token_click",
        "on_token_hover" => "on_token_hover",
        "on_confirm" => "on_confirm",
        "on_dismiss" => "on_dismiss",
        "on_step" => "on_step",
        "on_open_change" => "on_open_change",
        _ => return None,
    })
}

fn unknown_method(name: &str) -> String {
    match style::suggest(name) {
        Some(candidate) => format!("unknown element method `{name}` (did you mean `{candidate}`?)"),
        None => format!(
            "unknown element method `{name}`; it is neither a style method nor one of \
             child, children, when, on_click, on_change, disabled, selected, checked, \
             overflow_scroll, overflow_x_scroll, overflow_y_scroll, overflow_scrollbar, \
             overflow_x_scrollbar, overflow_y_scrollbar"
        ),
    }
}

fn refuse_nested_view_mutation(ctx: &Ctx<'_>, api: &str, action: &str) -> JsResult<()> {
    let Some(phase @ (ScopePhase::Render | ScopePhase::Layout)) = scope::current_phase() else {
        return Ok(());
    };
    Err(Exception::throw_type(
        ctx,
        &format!(
            "{api} cannot run during {}; {action} retained views from init(), an event handler \
             or a task",
            phase.as_str()
        ),
    ))
}

fn nested_view_needs_call(ctx: &Ctx<'_>, api: &str) -> JsError {
    Exception::throw_type(
        ctx,
        &format!("{api} needs a live host call; use it from init(), an event handler or a task"),
    )
}

fn upgrade(runtime: &Weak<ShellRuntime>, ctx: &Ctx<'_>) -> JsResult<Rc<ShellRuntime>> {
    runtime
        .upgrade()
        .ok_or_else(|| Exception::throw_message(ctx, "the shell runtime has already shut down"))
}

/// Turns a QuickJS error into a message that includes the script's own stack,
/// which is the part an author actually needs.
#[derive(Debug)]
struct CodeError {
    message: String,
    cacheable: bool,
}

impl std::fmt::Display for CodeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CodeError {}

impl CodeError {
    fn capture(ctx: &Ctx<'_>, error: JsError) -> Self {
        if !matches!(error, JsError::Exception) {
            return Self {
                cacheable: matches!(
                    error,
                    JsError::Resolving { .. } | JsError::DuplicateExports | JsError::InvalidExport
                ),
                message: error.to_string(),
            };
        }
        let value = ctx.catch();
        // The engine marks interrupts uncatchable. Its OOM exception has no
        // distinct class; inspect that native InternalError before formatting.
        let interrupted = unsafe { rquickjs::qjs::JS_IsUncatchableError(value.as_raw()) };
        let out_of_memory = value.as_exception().is_some_and(|error| {
            error.message().as_deref() == Some("out of memory")
                && error
                    .as_object()
                    .get::<_, String>("name")
                    .is_ok_and(|name| name == "InternalError")
        });
        let cacheable = !value.is_null() && !interrupted && !out_of_memory;
        Self {
            message: describe_exception(&value),
            cacheable,
        }
    }
}

fn describe(ctx: &Ctx<'_>, error: JsError) -> String {
    if !matches!(error, JsError::Exception) {
        return error.to_string();
    }
    describe_exception(&ctx.catch())
}

fn describe_exception(value: &Value<'_>) -> String {
    match value.as_exception() {
        Some(exception) => match exception.stack() {
            Some(stack) => format!(
                "{}\n{stack}",
                exception.message().unwrap_or_else(|| "error".into())
            ),
            None => exception.message().unwrap_or_else(|| "error".into()),
        },
        None => format!("{value:?}"),
    }
}

fn js_setup_error(error: JsError) -> anyhow::Error {
    anyhow!("failed to start the JavaScript runtime: {error}")
}
