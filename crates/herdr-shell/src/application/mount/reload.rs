//! Reload the mounted view in its own runtime.
//! Evaluation and construction must both succeed before retiring the old
//! generation. A failed save leaves the last working view and tasks alive.

use std::{
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use anyhow::{Context as _, Result, bail};
use gpui::{AnyWindowHandle, App, Entity, Task, Window};

use crate::{
    quickjs::ShellRuntime,
    runtime::scope,
    view::ScriptView,
    view::root::{ShellRoot, ToastLevel, ToastRequest},
};

use crate::application::watch::SourceWatcher;

pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Dropping this handle stops the watcher. It never keeps the view alive.
#[must_use = "dropping the handle stops the watcher"]
pub struct Watcher {
    _task: Task<()>,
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

        Ok(Self { _task: task })
    }
}

impl ShellRuntime {
    /// Starts watching an application mounted with [`Self::try_load`].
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

    /// Rebuilds the snapshot for an application mounted by [`Self::try_load`] after host-owned state changes.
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
