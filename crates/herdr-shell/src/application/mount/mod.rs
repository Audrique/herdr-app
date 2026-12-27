//! Desktop chooses the policy. Each mounted copy gets a distinct task lifetime.
mod check;
#[cfg(feature = "render-test-support")]
pub use check::DescriptionSession;
#[cfg(test)]
mod tests;

use super::ApplicationSource;
use crate::{
    host::policy::Policy,
    quickjs::ShellRuntime,
    runtime::scope::{self, ScopePhase},
    view::{
        ScriptView,
        root::{MountedApplication, ShellRoot},
    },
};
use anyhow::{Context as _, Result, bail};
use gpui::{App, AppContext as _, Entity, Window};
use std::{path::Path, rc::Rc};

fn load_view_with_policy(
    runtime: &Rc<ShellRuntime>,
    source: &ApplicationSource,
    policy: Policy,
    window: &mut Window,
    cx: &mut App,
) -> Result<Entity<ScriptView>> {
    let policy = Rc::new(policy);
    let loaded = {
        let (_scope, _) =
            scope::enter_with_runtime(runtime, window, cx, ScopePhase::Task, None, policy.clone());
        runtime.load_view_source(source).and_then(|view_type| {
            runtime.instantiate_view_with_policy(&view_type, policy.clone(), window, cx)
        })
    };

    if loaded.is_err() {
        crate::quickjs::cancel_policy_tasks(&policy);
    }
    loaded
}

impl ShellRuntime {
    pub(crate) fn mounted_application<'a>(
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

    /// Mount with the host's policy. A manifest can request permissions but
    /// reading it never authorizes them.
    pub fn try_load(
        self: &Rc<Self>,
        root: impl AsRef<Path>,
        policy: Policy,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<ShellRoot>> {
        self.mount(ApplicationSource::open(root.as_ref())?, policy, window, cx)
    }

    fn mount(
        self: &Rc<Self>,
        source: ApplicationSource,
        policy: Policy,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<ShellRoot>> {
        let view = load_view_with_policy(self, &source, policy, window, cx)?;
        Ok(cx.new(|cx| ShellRoot::with_application(view, source.root, source.entry, window, cx)))
    }
}
