//! Each evaluated revision owns its imports and source tracking. QuickJS caches
//! modules by name, so reloads need a new tag even for the same absolute path.
pub(in crate::quickjs) mod builtins;
pub(crate) use builtins::BUILTIN_SPECIFIERS;
pub(in crate::quickjs) mod cache;
pub(crate) mod exports;
pub(in crate::quickjs) mod host;
pub(in crate::quickjs) mod load;
pub(in crate::quickjs) mod standard;
use crate::application::ApplicationSource;
use crate::application::dependencies::{GitDependencyStore, MaterializedDependency};
use crate::host::policy::Policy;
use crate::quickjs::execution::errors::CodeError;
use crate::quickjs::execution::tasks;
use crate::quickjs::modules::builtins::builtin_specifiers;
use crate::quickjs::{MAX_MODULE_BYTES, ShellRuntime};
use crate::runtime::scope;
use crate::runtime::scope::ScopePhase;
use anyhow::{Context as _, Result, anyhow};
use gpui::{App, Window};
use rquickjs::function::Func;
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::{Declared, Module};
use rquickjs::{Ctx, Error as JsError, Exception, Function, Result as JsResult, Value};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::rc::{Rc, Weak};

use std::path::PathBuf;

#[derive(Clone, Default)]
pub(in crate::quickjs) struct AppModules(Rc<ModuleRegistry>);

#[derive(Default)]
struct ModuleRegistry {
    generation: Cell<u64>,
    live: RefCell<HashMap<u64, Weak<Registration>>>,
}

pub(in crate::quickjs) type ApplicationModuleLease = Rc<Registration>;

pub(in crate::quickjs) struct Registration {
    registry: Rc<ModuleRegistry>,
    generation: u64,
    root: PathBuf,
    dependencies: BTreeMap<String, MaterializedDependency>,
    pub(in crate::quickjs) sources: Rc<cache::SourceFiles>,
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.registry.live.borrow_mut().remove(&self.generation);
    }
}

fn prepare_module(
    store: &GitDependencyStore,
    directory: &Path,
    entry: &str,
) -> Result<(PathBuf, BTreeMap<String, MaterializedDependency>)> {
    let source = ApplicationSource::for_entry(directory, entry)?;
    Ok((source.root().to_owned(), source.dependencies(store)?))
}

impl AppModules {
    #[cfg(test)]
    fn register(&self, root: PathBuf) -> ApplicationModuleLease {
        self.register_with_dependencies(root, BTreeMap::new())
    }

    pub(in crate::quickjs) fn register_with_dependencies(
        &self,
        root: PathBuf,
        dependencies: BTreeMap<String, MaterializedDependency>,
    ) -> ApplicationModuleLease {
        let generation = self
            .0
            .generation
            .get()
            .checked_add(1)
            .expect("module generation exhausted");
        self.0.generation.set(generation);
        let lease = Rc::new(Registration {
            registry: self.0.clone(),
            generation,
            root,
            dependencies,
            sources: Rc::new(cache::SourceFiles::default()),
        });
        self.0
            .live
            .borrow_mut()
            .insert(generation, Rc::downgrade(&lease));
        lease
    }

    fn importer<'a>(&self, name: &'a str) -> Option<(ApplicationModuleLease, &'a Path)> {
        let (path, tag) = name.rsplit_once("?v=")?;
        let generation = tag.parse::<u64>().ok()?;
        let lease = self.0.live.borrow().get(&generation)?.upgrade()?;
        let path = Path::new(path);
        if path.starts_with(&lease.root)
            || lease
                .dependencies
                .values()
                .any(|dependency| path.starts_with(&dependency.root))
        {
            Some((lease, path))
        } else {
            None
        }
    }

    #[cfg(test)]
    pub(in crate::quickjs) fn registration_count(&self) -> usize {
        self.0.live.borrow().len()
    }

    #[cfg(test)]
    pub(in crate::quickjs) fn generation(&self) -> u64 {
        self.0.generation.get()
    }
}

impl Registration {
    pub(in crate::quickjs) fn tag(&self, path: &Path) -> String {
        format!("{}?v={}", path.display(), self.generation)
    }

    fn candidate(&self, base: &Path, name: &str) -> Option<(PathBuf, &Path)> {
        let importing_dependency = self
            .dependencies
            .values()
            .find(|dependency| base.starts_with(&dependency.root));
        let (joined, boundary) = if name.starts_with('.') {
            let boundary = importing_dependency
                .map(|dependency| dependency.root.as_path())
                .unwrap_or(&self.root);
            (base.parent()?.join(name), boundary)
        } else if let Some((dependency_name, dependency)) = self
            .dependencies
            .iter()
            .filter(|(dependency_name, _)| {
                name == dependency_name.as_str()
                    || name
                        .strip_prefix(dependency_name.as_str())
                        .is_some_and(|tail| tail.starts_with('/'))
            })
            .max_by_key(|(dependency_name, _)| dependency_name.len())
        {
            if name == dependency_name {
                return Some((dependency.entry.clone(), dependency.root.as_path()));
            }
            let subpath = name.strip_prefix(dependency_name)?.strip_prefix('/')?;
            (dependency.root.join(subpath), dependency.root.as_path())
        } else if importing_dependency.is_some() {
            return None;
        } else {
            (self.root.join(name), self.root.as_path())
        };

        let js = joined.with_extension("js");
        let fallback = (js != joined).then_some(js);
        for candidate in std::iter::once(joined).chain(fallback) {
            self.sources.record(&candidate);
            match candidate.metadata() {
                Ok(metadata) if metadata.is_file() => {
                    let path = candidate
                        .canonicalize()
                        .inspect_err(|error| {
                            if transient_source_io(error) {
                                self.sources.transient_failure.set(true);
                            }
                        })
                        .ok()?;
                    return Some((path, boundary));
                }
                Err(error) if transient_source_io(&error) => {
                    self.sources.transient_failure.set(true)
                }
                _ => {}
            }
        }
        None
    }
}

impl Resolver for AppModules {
    fn resolve<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> JsResult<String> {
        let Some((application, importer)) = self.importer(base) else {
            return Err(Exception::throw_message(
                ctx,
                &format!("cannot identify the application importing `{name}` from `{base}`"),
            ));
        };
        let Some((path, boundary)) = application.candidate(importer, name) else {
            if !name.starts_with('.') && !name.contains('/') {
                return Err(Exception::throw_message(
                    ctx,
                    &format!(
                        "cannot resolve module `{name}`: this runtime's built-in modules are {}, \
                         and an application may otherwise import only its own files. If the \
                         script expects a module this runtime does not have, the two are \
                         different versions.",
                        builtin_specifiers()
                    ),
                ));
            }
            return Err(Exception::throw_message(
                ctx,
                &format!("cannot resolve module `{name}` from `{base}`"),
            ));
        };

        if !path.starts_with(boundary) {
            return Err(Exception::throw_message(
                ctx,
                &format!(
                    "module `{name}` resolves outside the application directory `{}`",
                    boundary.display()
                ),
            ));
        }

        Ok(application.tag(&path))
    }
}

impl Loader for AppModules {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> JsResult<Module<'js, Declared>> {
        let Some((application, path)) = self.importer(name) else {
            return Err(Exception::throw_message(
                ctx,
                &format!("no active application for module `{name}`"),
            ));
        };
        application.sources.record(path);
        let source = read_module_source(path).map_err(|error| {
            if error
                .downcast_ref::<CodeError>()
                .is_none_or(|error| !error.cacheable)
            {
                application.sources.transient_failure.set(true);
            }
            Exception::throw_message(ctx, &error.to_string())
        })?;
        Module::declare(ctx.clone(), name, source)
    }
}

pub(in crate::quickjs) fn transient_source_io(error: &std::io::Error) -> bool {
    use std::io::ErrorKind;
    // Windows sharing/lock violations can appear as PermissionDenied mid-save.
    (cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33)))
        || !matches!(
            error.kind(),
            ErrorKind::InvalidData | ErrorKind::PermissionDenied | ErrorKind::NotFound
        )
}

#[cfg(test)]
thread_local! {
    pub(in crate::quickjs) static SOURCE_READ_FAILURE: RefCell<Option<(PathBuf, std::io::Error)>> = const { RefCell::new(None) };
}

pub(in crate::quickjs) fn read_module_source(path: &Path) -> Result<String> {
    use std::io::Read as _;

    let read = || -> Result<String> {
        #[cfg(test)]
        if let Some(error) = SOURCE_READ_FAILURE.with(|failure| {
            let mut failure = failure.borrow_mut();
            if failure.as_ref().is_some_and(|(target, _)| target == path) {
                failure.take().map(|(_, error)| error)
            } else {
                None
            }
        }) {
            return Err(error.into());
        }
        let mut file = std::fs::File::open(path)
            .with_context(|| format!("reading module {}", path.display()))?;
        let size = file.metadata()?.len();
        if size > MAX_MODULE_BYTES {
            anyhow::bail!(
                "module `{}` is {size} bytes, over the {MAX_MODULE_BYTES}-byte limit",
                path.display()
            );
        }
        let mut source = String::with_capacity(size as usize);
        file.by_ref()
            .take(MAX_MODULE_BYTES + 1)
            .read_to_string(&mut source)
            .with_context(|| format!("reading module {}", path.display()))?;
        if source.len() as u64 > MAX_MODULE_BYTES {
            anyhow::bail!(
                "module `{}` grew over the {MAX_MODULE_BYTES}-byte limit",
                path.display()
            );
        }
        Ok(source)
    };
    read().map_err(|error| {
        CodeError {
            cacheable: !error
                .downcast_ref::<std::io::Error>()
                .is_some_and(transient_source_io),
            message: format!("{error:#}"),
        }
        .into()
    })
}

impl ShellRuntime {
    /// Compiles a module and checks a named export without evaluating the module.
    pub fn check_module(directory: &Path, entry: &str, export: &str, policy: Policy) -> Result<()> {
        let runtime = Self::interpreter(
            GitDependencyStore::for_user()?,
            host::HostModuleLoader::for_check(&policy),
        )?;
        let (root, dependencies) = prepare_module(&runtime.dependency_store, directory, entry)?;
        let lease = runtime
            .app_modules
            .register_with_dependencies(root, dependencies);
        let name = lease.tag(&lease.root.join(".herdr-check.js"));
        let specifier = serde_json::to_string(&format!("./{entry}"))?;
        let export = serde_json::to_string(export)?;
        // QuickJS links every static import before evaluating the graph. This last
        // import always fails to link, even after the requested export was found.
        // Its name is fresh so an error from the mod cannot be mistaken for ours.
        let nonce = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), &name);
        let stop = format!("__herdr_link_check_{nonce:016x}__");
        let expected = format!("Could not find export '{stop}' in module 'gpui-shell'");
        let source = format!(
            "import {{ {export} as entry }} from {specifier};\n\
            import {{ {stop} }} from 'gpui-shell';"
        );
        runtime.with_js(
            |ctx| match Module::declare(ctx.clone(), name, source)?.eval() {
                Err(JsError::Exception) => {
                    let error = ctx.catch();
                    if error.as_exception().and_then(Exception::message).as_deref()
                        == Some(expected.as_str())
                    {
                        Ok(())
                    } else {
                        Err(ctx.throw(error))
                    }
                }
                Err(error) => Err(error),
                Ok(_) => Err(Exception::throw_message(
                    ctx,
                    "module export check did not stop at linking",
                )),
            },
        )
    }

    /// Invokes one export without mounting a view. The returned future owns the runtime
    /// so dropping it on window close also cancels the script's pending host work.
    pub fn call_module(
        directory: &Path,
        entry: &'static str,
        export: &'static str,
        argument: &serde_json::Value,
        policy: Rc<Policy>,
        window: &mut Window,
        cx: &mut App,
    ) -> impl std::future::Future<Output = Result<String>> + use<> {
        let directory = directory.to_path_buf();
        let prepare = cx.background_executor().spawn(async move {
            prepare_module(&GitDependencyStore::for_user()?, &directory, entry)
        });
        let window = window.window_handle();
        let mut app = cx.to_async();
        let argument = serde_json::to_string(argument);
        async move {
            let (root, dependencies) = prepare.await?;
            let argument = argument?;
            let call = window.update(&mut app, |_, window, cx| {
                let runtime = Self::new_isolated()?;
                let lease = runtime
                    .app_modules
                    .register_with_dependencies(root, dependencies);
                ModuleCall {
                    lease,
                    entry,
                    export,
                    argument,
                    policy,
                }
                .invoke(runtime, window, cx)
            })??;
            call.await
        }
    }
}

struct ModuleCall {
    lease: ApplicationModuleLease,
    entry: &'static str,
    export: &'static str,
    argument: String,
    policy: Rc<Policy>,
}

impl ModuleCall {
    fn invoke(
        self,
        runtime: Rc<ShellRuntime>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<impl std::future::Future<Output = Result<String>> + use<>> {
        let Self {
            lease,
            entry,
            export,
            argument,
            policy,
        } = self;
        let name = lease.tag(&lease.root.join(".herdr-call.js"));
        let specifier = serde_json::to_string(&format!("./{entry}"))?;
        let export = serde_json::to_string(export)?;
        let source = format!(
            r#"
            export async function invoke(arg, resolve, reject) {{
                try {{
                    const handler = (await import({specifier}))[{export}];
                    if (typeof handler !== "function") throw new TypeError("Expected a function export " + {export});
                    resolve(await handler(arg));
                }} catch (error) {{
                    reject(error);
                }}
            }}
        "#
        );
        let (tx, rx) = async_channel::bounded(1);
        let reject = tx.clone();
        {
            let (_scope, _) = scope::enter_with_application(
                &runtime,
                window,
                cx,
                ScopePhase::Event,
                None,
                policy,
                None,
            );
            runtime.with_jit_suspended(|| {
                runtime.with_js(|ctx| {
                    let (module, loaded) = Module::declare(ctx.clone(), name, source)?.eval()?;
                    loaded.finish::<()>()?;
                    let invoke: Function = module.get("invoke")?;
                    let resolve = Func::from(move |value: Value<'_>| {
                        let result = value
                            .as_string()
                            .and_then(|s| s.to_string().ok())
                            .ok_or_else(|| "expected a string result".to_owned());
                        let _ = tx.try_send(result);
                    });
                    let reject = Func::from(move |value: Value<'_>| {
                        let ctx = value.ctx();
                        let error = CodeError::capture(ctx, ctx.throw(value.clone()));
                        let _ = reject.try_send(Err(error.to_string()));
                    });
                    invoke.call::<_, Value>((ctx.json_parse(argument)?, resolve, reject))?;
                    Ok(())
                })
            })?;
            tasks::drain_jobs_transactionally(&runtime, window, cx)?;
        }
        Ok(async move {
            let result = rx
                .recv()
                .await
                .map_err(|_| anyhow!("module call ended without a result"))?;
            drop((lease, runtime));
            result.map_err(anyhow::Error::msg)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{AppModules, Policy, ShellRuntime, host};
    use crate::application::dependencies::{GitDependencyStore, MaterializedDependency};
    use std::collections::BTreeMap;
    use std::process::Command;

    #[test]
    fn gpui_module_exports_div() {
        let runtime = ShellRuntime::new_isolated().expect("runtime");
        runtime
            .load_source(
                "gpui-import.js",
                r#"
import { div, View } from "gpui";
export default class Panel extends View { render() { return div(); } }
"#,
            )
            .expect("gpui is an importable built-in module");
    }

    #[test]
    fn registrations_for_the_same_root_are_generation_scoped_and_leased() {
        let modules = AppModules::default();
        let root = std::env::temp_dir().join("gpui-shell-module-lifecycle");

        let first = modules.register(root.clone());
        let second = modules.register(root.clone());

        assert_ne!(first.generation, second.generation);
        assert_eq!(modules.registration_count(), 2);

        let retained = first.clone();
        drop(first);
        assert_eq!(modules.registration_count(), 2);
        drop(retained);
        assert_eq!(modules.registration_count(), 1);
        drop(second);
        assert_eq!(modules.registration_count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn generation_tags_do_not_truncate_real_module_paths() {
        let directory = crate::tests::TempTree::new("shell?v=app");
        directory.write("main.js", "export { start } from './feature.js';");
        directory.write("feature.js", "export function start() {}");
        ShellRuntime::check_module(directory.path(), "main.js", "start", Policy::new()).unwrap();
    }

    #[test]
    fn importer_tags_select_the_exact_same_root_generation() {
        let modules = AppModules::default();
        let root = std::env::temp_dir().join("gpui-shell-module-generation");
        let first = modules.register(root.clone());
        let second = modules.register(root.clone());

        let entry = root.join("main.js");
        let first_importer = first.tag(&entry);
        let second_importer = second.tag(&entry);
        let (active, path) = modules.importer(&first_importer).expect("first generation");
        assert!(std::rc::Rc::ptr_eq(&active, &first));
        assert_eq!(path, entry);
        assert!(
            modules
                .importer(&first.tag(&root.with_extension("other")))
                .is_none()
        );
        drop(first);
        drop(active);
        assert!(modules.importer(&first_importer).is_none());
        let (active, _) = modules
            .importer(&second_importer)
            .expect("second generation");
        assert!(std::rc::Rc::ptr_eq(&active, &second));
    }

    #[test]
    fn an_older_same_root_class_keeps_its_import_generation() {
        let runtime = ShellRuntime::new_isolated().expect("runtime");
        let temp = crate::tests::TempTree::new("same-root-generation");
        let root = temp.path();
        std::fs::write(
            root.join("main.js"),
            "import './feature.js';\n\
             export default class Panel {\n\
               static async label() { return (await import('./feature.js')).label; }\n\
             }",
        )
        .expect("entry module");
        std::fs::write(root.join("feature.js"), "export const label = 'first';")
            .expect("first feature");

        let first = runtime.load_app(root, "main.js").expect("first load");
        std::fs::write(root.join("feature.js"), "export const label = 'second';")
            .expect("second feature");
        let second = runtime.load_app(root, "main.js").expect("second load");

        let label = |view_type: &crate::quickjs::ViewType| {
            runtime
                .with_js(|ctx| {
                    let class = view_type.value.clone().restore(ctx)?;
                    let label: rquickjs::Function = class.get("label")?;
                    label.call::<_, rquickjs::Promise>(())?.finish::<String>()
                })
                .expect("dynamic import")
        };
        assert_eq!(label(&first), "first");
        assert_eq!(label(&second), "second");

        drop(first);
        drop(second);
        assert_eq!(
            runtime.app_modules.registration_count(),
            2,
            "evaluated versions stay registered for reopened copies and dynamic imports"
        );
    }

    #[test]
    fn a_failed_load_releases_its_module_registration() {
        let runtime = ShellRuntime::new_isolated().expect("runtime");
        let temp = crate::tests::TempTree::new("failed-module-generation");
        let root = temp.path();
        std::fs::write(
            root.join("main.js"),
            "import './missing.js'; export default class Panel {}",
        )
        .expect("entry module");

        runtime
            .load_app(root, "main.js")
            .expect_err("missing import must reject the load");
        assert_eq!(runtime.app_modules.registration_count(), 0);
    }

    #[test]
    fn a_bare_dependency_import_loads_its_entry_and_relative_modules() {
        let runtime = ShellRuntime::new_isolated().expect("runtime");
        let temp = crate::tests::TempTree::new("third-party-module");
        let root = temp.path();
        let application = root.join("application");
        let dependency = root.join("dependency");
        std::fs::create_dir_all(&application).expect("application directory");
        std::fs::create_dir_all(&dependency).expect("dependency directory");
        std::fs::write(
            dependency.join("index.js"),
            "export { label } from './theme.js';",
        )
        .expect("dependency entry");
        std::fs::write(
            dependency.join("theme.js"),
            "export const label = 'third party'; export const tone = 'dark';",
        )
        .expect("dependency relative module");

        let application = application.canonicalize().expect("application root");
        let dependency = dependency.canonicalize().expect("dependency root");
        let mut dependencies = BTreeMap::new();
        dependencies.insert(
            "omarchy-ui".to_owned(),
            MaterializedDependency {
                entry: dependency.join("index.js"),
                root: dependency,
            },
        );
        let lease = runtime
            .app_modules
            .register_with_dependencies(application.clone(), dependencies);
        let generation = lease.generation;
        let view_type = runtime
            .load_source_with_lease(
                &format!("{}/main.js?v={generation}", application.display()),
                "import { label } from 'omarchy-ui'; import { tone } from 'omarchy-ui/theme.js'; export default class Panel { static label() { return `${label}:${tone}`; } }",
                Some(lease),
                None,
            )
            .expect("third-party module graph");

        let label = runtime
            .with_js(|ctx| {
                let class = view_type.value.clone().restore(ctx)?;
                let label: rquickjs::Function = class.get("label")?;
                label.call::<_, String>(())
            })
            .expect("dependency export");
        assert_eq!(label, "third party:dark");
    }

    #[test]
    fn a_dependency_relative_import_cannot_escape_its_checkout() {
        let runtime = ShellRuntime::new_isolated().expect("runtime");
        let temp = crate::tests::TempTree::new("third-party-escape");
        let root = temp.path();
        let application = root.join("application");
        let dependency = root.join("dependency");
        std::fs::create_dir_all(&application).expect("application directory");
        std::fs::create_dir_all(&dependency).expect("dependency directory");
        std::fs::write(root.join("secret.js"), "export const secret = true;")
            .expect("outside module");
        std::fs::write(
            dependency.join("index.js"),
            "export { secret } from '../secret.js';",
        )
        .expect("dependency entry");

        let application = application.canonicalize().expect("application root");
        let dependency = dependency.canonicalize().expect("dependency root");
        let mut dependencies = BTreeMap::new();
        dependencies.insert(
            "third-party".to_owned(),
            MaterializedDependency {
                entry: dependency.join("index.js"),
                root: dependency,
            },
        );
        let lease = runtime
            .app_modules
            .register_with_dependencies(application.clone(), dependencies);
        let generation = lease.generation;
        let error = runtime
            .load_source_with_lease(
                &format!("{}/main.js?v={generation}", application.display()),
                "import 'third-party'; export default class Panel {}",
                Some(lease),
                None,
            )
            .expect_err("dependency traversal must be refused");

        assert!(error.to_string().contains("outside"), "{error:#}");
    }

    #[test]
    fn loading_an_application_fetches_its_manifest_git_dependencies() {
        let temp = crate::tests::TempTree::new("fetch-module");
        let root = temp.path();
        let application = root.join("application");
        let remote = root.join("remote");
        let cache = root.join("cache");
        std::fs::create_dir_all(&application).expect("application directory");
        std::fs::create_dir_all(&remote).expect("remote directory");
        let git = |arguments: &[&str]| {
            let output = Command::new("git")
                .args(arguments)
                .current_dir(&remote)
                .output()
                .expect("git fixture command");
            assert!(
                output.status.success(),
                "git {} failed: {}",
                arguments.join(" "),
                String::from_utf8_lossy(&output.stderr)
            );
        };
        git(&["init", "--initial-branch=main"]);
        git(&["config", "user.name", "gpui-shell test"]);
        git(&["config", "user.email", "gpui-shell@example.invalid"]);
        std::fs::create_dir_all(remote.join("dist")).expect("dependency dist directory");
        std::fs::write(
            remote.join("dist/public.js"),
            "export const label = 'downloaded from package main';",
        )
        .expect("dependency source");
        std::fs::write(
            remote.join("package.json"),
            r#"{ "main": "dist/public.js" }"#,
        )
        .expect("dependency package manifest");
        git(&["add", "."]);
        git(&["commit", "-m", "dependency"]);

        std::fs::write(
            application.join(crate::application::manifest::MANIFEST_FILE),
            format!(
                r#"{{
                    "id": "com.example.fetch",
                    "name": "Fetch",
                    "entry": "main.js",
                    "dependencies": {{ "omarchy-ui": {} }}
                }}"#,
                serde_json::to_string(&format!("file://{}#main", remote.display()))
                    .expect("remote URL")
            ),
        )
        .expect("application manifest");
        std::fs::write(
            application.join("main.js"),
            "import { label } from 'omarchy-ui'; export default class Panel { static label() { return label; } }",
        )
        .expect("application source");

        let runtime = ShellRuntime::interpreter(
            GitDependencyStore::new(cache),
            host::HostModuleLoader::default(),
        )
        .expect("runtime");
        let view_type = runtime
            .load_app(&application, "main.js")
            .expect("application load");
        let label = runtime
            .with_js(|ctx| {
                let class = view_type.value.clone().restore(ctx)?;
                let label: rquickjs::Function = class.get("label")?;
                label.call::<_, String>(())
            })
            .expect("dependency export");
        assert_eq!(label, "downloaded from package main");
    }
}
