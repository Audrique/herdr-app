//! Debounce source edits and reload the mounted view in its own runtime.
//! Evaluation and construction must both succeed before retiring the old
//! generation. A failed save leaves the last working view and tasks alive.

use std::{
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context as _, Result, bail};
use gpui::{AnyWindowHandle, App, Entity, Task, Window};

use crate::{
    engine::ShellRuntime,
    root::{MountedApplication, ShellRoot, ToastLevel, ToastRequest},
    scope,
    view::ScriptView,
};

/// Whether a path relative to an application root is a relevant source/asset
/// change. Explicitly imported files are tracked separately, even when ignored.
pub fn application_file_counts(path: &Path) -> bool {
    if path == Path::new("jsconfig.json")
        || path.file_name().is_some_and(|name| name == "gpui-kit.d.ts")
    {
        return false;
    }
    path.components().all(|component| {
        let name = component.as_os_str().to_string_lossy();
        !name.starts_with('.') && !name.ends_with('~') && name != "node_modules"
    })
}

/// The default quiet period. An editor writes a file several times in a burst —
/// truncate, write, rename — and each of those is a distinct change. Reloading
/// on the first one would evaluate a half-written module.
const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(200);

/// How deep the scan descends before it gives up. An application directory is
/// flat by design; the limit exists so a symlink farm or a vendored package
/// tree cannot turn one poll into an unbounded walk.
const MAX_DEPTH: usize = 8;

/// The most files one scan will stat. Same reasoning as [`MAX_DEPTH`]: a poll
/// repeats for the lifetime of the watcher and must have a bounded cost.
const MAX_FILES: usize = 4096;

/// Extensions a reload can be triggered by. Only sources the runtime actually
/// evaluates count — a change to a README should not restart the application.
const SOURCE_EXTENSIONS: [&str; 2] = ["js", "mjs"];

/// Directory names that are never application source, skipped before their
/// contents are stated. Hidden entries are skipped separately.
const SKIPPED_DIRECTORIES: [&str; 2] = ["node_modules", "target"];

/// Report a change once the source tree has been quiet for a full debounce interval.
pub(crate) struct SourceWatcher {
    directory: PathBuf,
    debounce: Duration,
    stamp: TreeStamp,
    changed_at: Option<Instant>,
}

impl SourceWatcher {
    /// Capture the baseline immediately so the first poll can detect a save.
    pub(crate) fn new(directory: PathBuf) -> Result<Self> {
        let stamp = scan(&directory)?;
        Ok(Self {
            directory,
            debounce: DEFAULT_DEBOUNCE,
            stamp,
            changed_at: None,
        })
    }

    /// Sets the debounce window: how long the tree has to stay still before a
    /// change is reported.
    ///
    /// Shorten it in tests, where the writes are deliberate and there is no
    /// burst to absorb. [`Duration::ZERO`] makes [`poll`] report a change on
    /// the very poll that observes it.
    ///
    /// [`poll`]: Self::poll
    #[cfg(test)]
    pub(crate) fn with_debounce(mut self, window: Duration) -> Self {
        self.debounce = window;
        self
    }

    /// Returns true when the tree changed since the last poll and has been
    /// still for at least the debounce window.
    ///
    /// Returns true at most once per burst: reporting clears the pending
    /// change, so a host that polls in a loop reloads once per save rather than
    /// once per poll. A directory that has been deleted reads as an empty tree,
    /// which is a change like any other and then stays quiet. A source tree
    /// beyond the scan limit returns an error rather than being watched only
    /// partially.
    pub(crate) fn poll(&mut self) -> Result<bool> {
        let stamp = scan(&self.directory)?;
        if stamp != self.stamp {
            self.stamp = stamp;
            self.changed_at = Some(Instant::now());
        }

        Ok(match self.changed_at {
            Some(at) if at.elapsed() >= self.debounce => {
                self.changed_at = None;
                true
            }
            _ => false,
        })
    }
}

/// A cheap summary of a source tree, compared for equality to detect a change.
///
/// It is three aggregates rather than a file list because a poll must not
/// allocate proportionally to the tree on every tick, and because equality is
/// the only question being asked. Each aggregate covers a case the others miss:
/// `newest` catches an edit in place, `files` catches an add or a delete, and
/// `bytes` catches an edit whose timestamp did not move — which happens on
/// filesystems with coarse timestamps, and in tests that write twice quickly.
///
/// What it cannot see is a change that preserves all three, such as swapping
/// two files' names. That is the honest cost of not using `notify`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct TreeStamp {
    newest: Option<SystemTime>,
    files: usize,
    bytes: u64,
}

/// Every watched file's newest modification time, plus the counts that make the
/// stamp sensitive to additions and edits.
///
/// A missing or unreadable directory is not an error: an application directory
/// can vanish mid-edit (a checkout, a move), and the watcher's job is to keep
/// running and report the tree it can see, which is an empty one.
fn scan(directory: &Path) -> Result<TreeStamp> {
    scan_with_limit(directory, MAX_FILES)
}

fn scan_with_limit(directory: &Path, max_files: usize) -> Result<TreeStamp> {
    let mut stamp = TreeStamp::default();
    let mut pending = vec![(directory.to_path_buf(), 0usize)];

    while let Some((dir, depth)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }

            // `DirEntry::file_type` does not follow symlinks, so a symlinked
            // directory is neither a file nor a directory here and is skipped.
            // That is what keeps a symlink cycle from hanging the poll.
            let Ok(file_type) = entry.file_type() else {
                continue;
            };

            if file_type.is_dir() {
                if depth < MAX_DEPTH && !SKIPPED_DIRECTORIES.contains(&name.as_ref()) {
                    pending.push((entry.path(), depth + 1));
                }
                continue;
            }

            if !file_type.is_file() || !is_source(&name) {
                continue;
            }

            let Ok(metadata) = entry.metadata() else {
                continue;
            };

            if stamp.files >= max_files {
                bail!(
                    "source watch for `{}` exceeds the {max_files}-file limit",
                    directory.display()
                );
            }

            stamp.files += 1;
            stamp.bytes = stamp.bytes.saturating_add(metadata.len());
            if let Ok(modified) = metadata.modified() {
                stamp.newest = Some(match stamp.newest {
                    Some(newest) => newest.max(modified),
                    None => modified,
                });
            }
        }
    }

    Ok(stamp)
}

/// Whether a file name is script source the runtime would evaluate.
fn is_source(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| SOURCE_EXTENSIONS.contains(&extension))
}

pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Dropping this handle stops the watcher. It never keeps the view alive.
#[must_use = "dropping the handle stops the watcher; use `.forget()` to keep it running"]
pub struct Watcher {
    task: Task<()>,
}

impl Watcher {
    pub(crate) fn start(
        view: &Entity<ScriptView>,
        directory: PathBuf,
        entry: impl Into<String>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self> {
        let entry = entry.into();
        let handle = window.window_handle();
        let mut watcher = SourceWatcher::new(directory)?;
        let view = view.downgrade();

        let task = cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(POLL_INTERVAL).await;

                // A full directory scan would block the UI thread.
                let (changed, scanned) = cx
                    .background_executor()
                    .spawn(async move {
                        let changed = watcher.poll();
                        (changed, watcher)
                    })
                    .await;
                watcher = scanned;

                let Some(view) = view.upgrade() else {
                    break;
                };

                let changed = match changed {
                    Ok(changed) => changed,
                    Err(error) => {
                        let message = format!("source watch stopped: {error:#}");
                        tracing::error!("{message}");
                        let _ = handle.update(cx, |_, window, cx| {
                            report_failure(handle, &message, window, cx);
                        });
                        break;
                    }
                };

                if !changed {
                    continue;
                }

                let reached = handle.update(cx, |_, window, cx| {
                    match reload(&view, &watcher.directory, &entry, window, cx) {
                        Ok(()) => {
                            tracing::info!("reloaded {}", watcher.directory.display());
                            retract_failure(handle, cx);
                        }
                        // `{error:#}` keeps the `anyhow` context chain, which is what
                        // names the file and the stage that failed.
                        Err(error) => {
                            let message = format!("{error:#}");
                            tracing::error!("reload failed: {message}");
                            report_failure(handle, &message, window, cx);
                        }
                    }
                });

                if reached.is_err() {
                    break;
                }
            }
        });

        Ok(Self { task })
    }

    /// Lets the watcher run for as long as the view does.
    pub fn forget(self) {
        self.task.detach();
    }
}

impl ShellRuntime {
    fn mounted_application<'a>(
        &self,
        root: &Entity<ShellRoot>,
        cx: &'a App,
    ) -> Result<&'a MountedApplication> {
        let app = root
            .read(cx)
            .application()
            .context("this ShellRoot does not contain a loaded script application")?;
        if !std::ptr::eq(app.view.read(cx).runtime().as_ref(), self) {
            bail!("this ShellRoot belongs to a different gpui-shell runtime");
        }
        Ok(app)
    }

    /// Starts watching an application previously mounted with [`Self::load`]
    /// or [`Self::try_load`].
    ///
    /// The root retains the resolved directory, manifest entry, and typed
    /// script view, so the host does not repeat metadata or downcast content.
    ///
    /// It reads that root, so the caller must not already be holding it: reach
    /// the window through `AnyWindowHandle::update` or `App::update_window`,
    /// not through `WindowHandle::<ShellRoot>::update`, which leases the root
    /// view for the length of its closure.
    pub fn watch(
        self: &Rc<Self>,
        root: &Entity<ShellRoot>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Watcher> {
        let app = self.mounted_application(root, cx)?.clone();
        Watcher::start(&app.view, app.root, app.entry, window, cx)
    }

    /// Reload the mounted view after a host file notification. A failed reload
    /// leaves the previous view running. Call from an event or task, outside
    /// rendering and layout. The replacement starts with its own initial state.
    pub fn reload_now(
        self: &Rc<Self>,
        root: &Entity<ShellRoot>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<()> {
        let app = self.mounted_application(root, cx)?.clone();
        reload(&app.view, &app.root, &app.entry, window, cx)
    }

    /// Rebuilds the snapshot for an application mounted by [`Self::load`] or
    /// [`Self::try_load`] after host-owned state changes.
    pub fn refresh(&self, root: &Entity<ShellRoot>, cx: &mut App) -> Result<()> {
        let view = self.mounted_application(root, cx)?.view.clone();
        view.update(cx, |view, cx| view.refresh(cx));
        Ok(())
    }
}

/// Replace a standing failure on repeated saves.
const RELOAD_TOAST: &str = "shell-reload";

fn report_failure(handle: AnyWindowHandle, message: &str, window: &mut Window, cx: &mut App) {
    let Some(root) = handle.downcast::<ShellRoot>() else {
        return;
    };
    let _ = root.update(cx, |root, _, cx| {
        root.push_toast(
            ToastRequest::new("Reload failed")
                .with_description(message.to_owned())
                .with_level(ToastLevel::Error)
                .with_timeout(None)
                .with_id(RELOAD_TOAST),
            window,
            cx,
        );
    });
}

fn retract_failure(handle: AnyWindowHandle, cx: &mut App) {
    let Some(root) = handle.downcast::<ShellRoot>() else {
        return;
    };
    let _ = root.update(cx, |root, _, cx| {
        root.remove_toast(RELOAD_TOAST, cx);
    });
}

pub(crate) fn reload(
    view: &Entity<ScriptView>,
    directory: &Path,
    entry: &str,
    window: &mut Window,
    cx: &mut App,
) -> Result<()> {
    if let Some(phase) = scope::current_phase()
        && !phase.allows_notify()
    {
        bail!(
            "a reload was requested during the {} phase; reload from an event, \
             a task, or a host timer instead",
            phase.as_str()
        );
    }

    let runtime = view.read(cx).runtime();
    let policy = view.read(cx).policy();
    let object = {
        let (_scope, _) = scope::enter_with_runtime(
            &runtime,
            window,
            cx,
            scope::ScopePhase::Task,
            Some(view.clone()),
            policy,
        );
        runtime
            .load_app(directory, entry)
            .with_context(|| format!("reloading {}", directory.display()))
            .and_then(|view_type| {
                runtime
                    .instantiate_for_view(&view_type, view.clone(), window, cx)
                    .with_context(|| format!("rebuilding the view from {}", directory.display()))
            })
    }?;

    let previous = view.read(cx).object().application_generation();
    let replacement = object.application_generation();
    if let Some(previous) = previous
        && replacement
            .as_ref()
            .is_none_or(|replacement| !Rc::ptr_eq(&previous, replacement))
    {
        let callbacks = runtime.release_application_generation(&previous, cx);
        if !callbacks.is_empty() {
            let summary = callbacks
                .into_iter()
                .map(|(api, count)| format!("{count} {api}"))
                .collect::<Vec<_>>()
                .join(", ");
            tracing::warn!(
                "reload cancelled pending script callbacks ({summary}). Re-register background work in init()"
            );
        }
    }

    view.update(cx, |view, cx| {
        view.replace_object(object);
        cx.notify();
    });
    window.refresh();

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct TempTree(PathBuf);

    impl TempTree {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);

            let unique = format!(
                "gpui-shell-watch-{label}-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            );
            let path = std::env::temp_dir().join(unique);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("creating the temporary tree");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }

        fn write(&self, name: &str, contents: &str) {
            std::fs::write(self.0.join(name), contents).expect("writing a source file");
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn quiet_directory_reports_no_change() {
        let tree = TempTree::new("quiet");
        tree.write("main.js", "export default class {}\n");

        let mut watcher = SourceWatcher::new(tree.path().to_path_buf())
            .unwrap()
            .with_debounce(Duration::ZERO);

        assert!(!watcher.poll().unwrap());
        assert!(!watcher.poll().unwrap());
    }

    #[test]
    fn touched_file_reports_a_change_once() {
        let tree = TempTree::new("touched");
        tree.write("main.js", "export default class {}\n");

        let mut watcher = SourceWatcher::new(tree.path().to_path_buf())
            .unwrap()
            .with_debounce(Duration::ZERO);
        assert!(!watcher.poll().unwrap());

        tree.write("main.js", "export default class { render() {} }\n");
        assert!(watcher.poll().unwrap(), "an edited source file is a change");
        assert!(
            !watcher.poll().unwrap(),
            "the change is reported once, not per poll"
        );
    }

    #[test]
    fn non_source_file_is_ignored() {
        let tree = TempTree::new("non-source");
        tree.write("main.js", "export default class {}\n");

        let mut watcher = SourceWatcher::new(tree.path().to_path_buf())
            .unwrap()
            .with_debounce(Duration::ZERO);

        tree.write("README.md", "notes\n");
        assert!(!watcher.poll().unwrap());
    }

    #[test]
    fn debounce_window_suppresses_a_burst() {
        let tree = TempTree::new("burst");
        tree.write("main.js", "export default class {}\n");

        let window = Duration::from_millis(300);
        let mut watcher = SourceWatcher::new(tree.path().to_path_buf())
            .unwrap()
            .with_debounce(window);

        // An editor's save: several writes in quick succession. None of them may
        // reload on its own, because the module is only whole after the last.
        tree.write("main.js", "");
        assert!(!watcher.poll().unwrap());
        tree.write("main.js", "export default class { render() {} }\n");
        assert!(!watcher.poll().unwrap());
        tree.write("helper.js", "export const helper = 1;\n");
        assert!(!watcher.poll().unwrap());

        std::thread::sleep(window + Duration::from_millis(120));
        assert!(
            watcher.poll().unwrap(),
            "the settled burst reloads exactly once"
        );
        assert!(!watcher.poll().unwrap());
    }

    #[test]
    fn missing_directory_does_not_panic() {
        let tree = TempTree::new("missing");
        tree.write("main.js", "export default class {}\n");

        let mut watcher = SourceWatcher::new(tree.path().to_path_buf())
            .unwrap()
            .with_debounce(Duration::ZERO);
        assert!(!watcher.poll().unwrap());

        std::fs::remove_dir_all(tree.path()).expect("removing the tree");

        // Losing the tree is a change like any other, and then the watcher goes
        // quiet instead of reporting a change on every tick.
        assert!(watcher.poll().unwrap());
        assert!(!watcher.poll().unwrap());
    }

    #[test]
    fn never_existing_directory_is_quiet() {
        let path = std::env::temp_dir().join("gpui-shell-watch-does-not-exist");
        let mut watcher = SourceWatcher::new(path)
            .unwrap()
            .with_debounce(Duration::ZERO);

        assert!(!watcher.poll().unwrap());
        assert!(!watcher.poll().unwrap());
    }

    #[test]
    fn nested_sources_are_watched_and_hidden_entries_are_not() {
        let tree = TempTree::new("nested");
        tree.write("main.js", "export default class {}\n");
        std::fs::create_dir_all(tree.path().join("lib")).expect("creating a nested directory");
        std::fs::create_dir_all(tree.path().join(".cache")).expect("creating a hidden directory");

        let mut watcher = SourceWatcher::new(tree.path().to_path_buf())
            .unwrap()
            .with_debounce(Duration::ZERO);

        std::fs::write(tree.path().join(".cache/main.js"), "ignored\n").expect("writing");
        assert!(
            !watcher.poll().unwrap(),
            "hidden directories are not application source"
        );

        std::fs::write(tree.path().join("lib/helper.js"), "export const a = 1;\n")
            .expect("writing");
        assert!(watcher.poll().unwrap(), "a nested source file is watched");
    }

    #[test]
    fn an_oversized_source_tree_is_refused_instead_of_partially_watched() {
        let tree = TempTree::new("oversized");
        tree.write("a.js", "export const a = 1;\n");
        tree.write("b.js", "export const b = 2;\n");

        let error = scan_with_limit(tree.path(), 1).unwrap_err();
        assert!(
            error.to_string().contains("exceeds the 1-file limit"),
            "the refusal should tell the host why hot reload cannot start: {error:#}"
        );
    }

    #[test]
    fn non_source_files_do_not_count_toward_the_source_limit() {
        let tree = TempTree::new("source-limit-ignores-readme");
        tree.write("main.js", "export default class {}\n");
        tree.write("README.md", "application notes\n");

        let stamp = scan_with_limit(tree.path(), 1)
            .expect("one source plus a README should fit a one-source limit");
        assert_eq!(stamp.files, 1);
    }

    #[test]
    fn a_non_source_tree_fits_a_zero_source_limit() {
        let tree = TempTree::new("zero-source-limit");
        tree.write("README.md", "application notes\n");

        let stamp = scan_with_limit(tree.path(), 0)
            .expect("non-source files should not consume the source-file budget");
        assert_eq!(stamp.files, 0);
    }
}
