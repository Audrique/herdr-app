use super::{ApplicationSource, ShellRuntime};
use anyhow::{Context as _, Result};
use gpui::{App, Context, IntoElement, Render, Window};
use std::rc::Rc;
#[cfg(feature = "render-test-support")]
use {
    super::{Entity, Policy, ScriptView, load_view_with_policy},
    std::path::Path,
};

/// Describe the same loaded JS view repeatedly without native materialization.
#[cfg(feature = "render-test-support")]
pub struct DescriptionSession {
    runtime: Rc<ShellRuntime>,
    view: Entity<ScriptView>,
    snapshot: Option<crate::RenderSnapshot>,
}

#[cfg(feature = "render-test-support")]
impl DescriptionSession {
    pub fn load(
        runtime: Rc<ShellRuntime>,
        root: impl AsRef<Path>,
        policy: Policy,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self> {
        let source = ApplicationSource::open(root.as_ref())?;
        let view = load_view_with_policy(&runtime, &source, Rc::new(policy), window, cx)?;
        Ok(Self {
            runtime,
            view,
            snapshot: None,
        })
    }

    pub fn describe(&mut self, window: &mut Window, cx: &mut App) -> Result<String> {
        let object = self.view.read(cx).object().clone();
        let policy = self.view.read(cx).policy();
        let snapshot =
            self.runtime
                .build_snapshot(&object, Some(self.view.clone()), policy, window, cx)?;
        let tree = snapshot.debug_tree();
        self.snapshot = Some(snapshot);
        Ok(tree)
    }
}

impl ShellRuntime {
    /// Build the eager native elements on a disposable root. Deferred slots,
    /// nested renders, layout, paint and future interactions do not run.
    pub fn check(
        self: &Rc<Self>,
        source: ApplicationSource,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<String> {
        let root = self.mount(source, window, cx)?;
        let view = root
            .read(cx)
            .application()
            .expect("mount always attaches an application")
            .view
            .clone();
        let object = view.read(cx).object().clone();
        let policy = view.read(cx).policy();
        let snapshot = self.build_snapshot(&object, Some(view), policy, window, cx)?;
        // Retained native state needs a current GPUI view even when
        // checking only constructs elements, without laying out their contents.
        struct CheckView {
            runtime: Rc<ShellRuntime>,
            snapshot: Option<crate::RenderSnapshot>,
            result: Option<Result<()>>,
        }
        impl Render for CheckView {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                if let Some(snapshot) = self.snapshot.take() {
                    self.result = Some(
                        crate::materialize::try_materialize(&self.runtime, &snapshot, window, cx)
                            .map(drop),
                    );
                }
                gpui::Empty
            }
        }
        let description = snapshot.debug_tree();
        let check = window.replace_root(cx, |_, _| CheckView {
            runtime: self.clone(),
            snapshot: Some(snapshot),
            result: None,
        });
        window.draw(cx).clear(cx);
        check
            .update(cx, |check, _| check.result.take())
            .context("check view was not rendered")??;
        Ok(description)
    }
}
