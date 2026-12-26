//! QuickJS ownership and the lifetime of values retained by Desktop.

pub(crate) mod bindings;
mod components;
mod create;
mod elements;
mod execution;
pub(crate) mod modules;
mod prelude;
#[cfg(test)]
mod tests;
mod views;

use crate::FrozenComponentRegistry;
use crate::application::dependencies::GitDependencyStore;
use crate::quickjs::bindings::{dock, sandbox};
use crate::quickjs::elements::templates;
use crate::quickjs::execution::tasks;
#[cfg(test)]
use crate::quickjs::modules::standard;
use crate::quickjs::modules::{AppModules, ApplicationModuleLease, cache};
use crate::quickjs::views::nested;
use crate::runtime::entities::EntityStore;
use crate::runtime::metrics::Metrics;
use crate::runtime::{ApplicationGeneration, CallbackArena, scope};
use crate::view::spec::SpecArena;
use anyhow::Result;
#[cfg(test)]
pub(crate) use execution::tasks::task_count;
pub(crate) use execution::tasks::{
    cancel_application_generation as cancel_application_tasks,
    cancel_policy as cancel_policy_tasks, cancel_view as cancel_view_tasks,
};
use gpui::{App, Global};
use rquickjs::{
    Context as JsContext, Ctx, Exception, FromJs, Function, Object, Persistent, Result as JsResult,
    Value,
};
use rquickjs_jit::JitRuntime;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::rc::{Rc, Weak};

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
    discovery: RefCell<Option<templates::Discovery>>,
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
    panel_scripts: RefCell<HashMap<String, Rc<dock::ScriptPanelClass>>>,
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
    code_cache: RefCell<BTreeMap<[u8; 32], Vec<Rc<cache::CachedCode>>>>,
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

impl Drop for ShellRuntime {
    fn drop(&mut self) {
        self.flush_component_state_releases();
        // Both hold `Persistent` script values, and a persistent handle
        // released after its runtime aborts the process.
        tasks::shutdown(self);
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

fn upgrade(runtime: &Weak<ShellRuntime>, ctx: &Ctx<'_>) -> JsResult<Rc<ShellRuntime>> {
    runtime
        .upgrade()
        .ok_or_else(|| Exception::throw_message(ctx, "the shell runtime has already shut down"))
}

impl ShellRuntime {
    pub fn component_registry(&self) -> &FrozenComponentRegistry {
        &self.components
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
}
