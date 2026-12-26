use crate::quickjs::execution::errors::CodeError;
use crate::quickjs::modules::{ApplicationModuleLease, cache, read_module_source};
use crate::quickjs::{LoadedApplication, ShellRuntime, ViewType};
use crate::runtime::{ApplicationGeneration, scope};
use crate::view::ScriptView;
use anyhow::{Result, anyhow};
use gpui::{App, Entity, Window};
use rquickjs::{Exception, Persistent, Value};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

impl ShellRuntime {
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
        let fingerprint = cache::fingerprint(&root, entry, &dependencies, revision);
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
                    .map(|view_type| cache::EvaluatedCode {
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
                let code = Rc::new(cache::CachedCode {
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

    pub(in crate::quickjs) fn load_source_with_lease(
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
}
