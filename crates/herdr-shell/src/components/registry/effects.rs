//! Native state installed by components belongs to the application generation.
//! Release it on reload or view removal, whichever happens first.
use crate::{ScriptView, ShellRuntime, runtime::ApplicationGeneration};
use gpui::{App, AppContext, Subscription, WeakEntity, Window};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
};

/// Cleanup runs before replacement and when the owning application is retired.
pub type ComponentAppEffectCleanup = Box<dyn FnOnce(&mut App)>;

struct Installed {
    revision: String,
    cleanup: ComponentAppEffectCleanup,
}

#[derive(Default)]
struct Revisions {
    pending: HashMap<String, String>,
    installed: HashMap<String, Installed>,
}

impl Revisions {
    fn queue(&mut self, key: &str, revision: &str) -> bool {
        if self.pending.get(key).is_some_and(|value| value == revision) {
            return false;
        }
        if self
            .installed
            .get(key)
            .is_some_and(|effect| effect.revision == revision)
        {
            self.pending.remove(key);
            return false;
        }
        self.pending.insert(key.to_owned(), revision.to_owned());
        true
    }
}

struct Generation {
    // Keep the allocation alive while its address is used as the key.
    application: Rc<ApplicationGeneration>,
    view: WeakEntity<ScriptView>,
    revisions: Revisions,
    _release: Subscription,
}

impl Generation {
    fn current(&self, key: &str, revision: &str) -> bool {
        self.application.is_active()
            && self
                .revisions
                .pending
                .get(key)
                .is_some_and(|r| r == revision)
    }

    fn cleanup(self, cx: &mut App) {
        for effect in self.revisions.installed.into_values() {
            (effect.cleanup)(cx);
        }
    }
}

#[derive(Default)]
pub(crate) struct AppEffects(RefCell<HashMap<usize, Generation>>);

impl AppEffects {
    pub(crate) fn retire(&self, application: &Rc<ApplicationGeneration>, cx: &mut impl AppContext) {
        let id = Rc::as_ptr(application) as usize;
        let view = self
            .0
            .borrow()
            .get(&id)
            .and_then(|owner| owner.view.upgrade());
        // If GPUI has already dropped the view, its release observer owns cleanup.
        if let Some(view) = view {
            view.update(cx, |_, cx| self.released(id, cx));
        }
    }

    fn released(&self, id: usize, cx: &mut App) {
        let generation = self.0.borrow_mut().remove(&id);
        if let Some(generation) = generation {
            generation.cleanup(cx);
        }
    }
}

/// A generation-bound capability for replacing application-wide native state
/// after the current render effect cycle.
#[derive(Clone)]
pub struct ComponentAppEffects {
    runtime: Weak<ShellRuntime>,
    application: Rc<ApplicationGeneration>,
    view: WeakEntity<ScriptView>,
}

impl ComponentAppEffects {
    pub(crate) fn new(
        runtime: &Rc<ShellRuntime>,
        application: Rc<ApplicationGeneration>,
        view: WeakEntity<ScriptView>,
    ) -> Self {
        Self {
            runtime: Rc::downgrade(runtime),
            application,
            view,
        }
    }

    fn id(&self) -> usize {
        Rc::as_ptr(&self.application) as usize
    }

    pub fn replace(
        &self,
        key: impl Into<String>,
        revision: impl Into<String>,
        window: &mut Window,
        cx: &mut App,
        install: impl FnOnce(&mut App) -> ComponentAppEffectCleanup + 'static,
    ) -> anyhow::Result<()> {
        let runtime = self
            .runtime
            .upgrade()
            .ok_or_else(|| anyhow::anyhow!("component app effect runtime has been released"))?;
        anyhow::ensure!(
            self.application.is_active(),
            "component app effect belongs to a retired application"
        );
        let view = self
            .view
            .upgrade()
            .ok_or_else(|| anyhow::anyhow!("component app effects require a live root view"))?;
        let (key, revision) = (key.into(), revision.into());
        let id = self.id();
        let mut generations = runtime.component_app_effects.0.borrow_mut();
        let owner = generations.entry(id).or_insert_with(|| {
            let weak = self.runtime.clone();
            let release = cx.observe_release(&view, move |_, cx| {
                if let Some(runtime) = weak.upgrade() {
                    runtime.component_app_effects.released(id, cx);
                }
            });
            Generation {
                application: self.application.clone(),
                view: view.downgrade(),
                revisions: Revisions::default(),
                _release: release,
            }
        });
        if !owner.revisions.queue(&key, &revision) {
            return Ok(());
        }
        drop(generations);
        let effects = self.clone();
        window.defer(cx, move |_, cx| effects.apply(key, revision, install, cx));
        Ok(())
    }

    fn apply(
        &self,
        key: String,
        revision: String,
        install: impl FnOnce(&mut App) -> ComponentAppEffectCleanup,
        cx: &mut App,
    ) {
        let Some(runtime) = self.runtime.upgrade() else {
            return;
        };
        let generations = &runtime.component_app_effects.0;
        let id = self.id();
        let previous = {
            let mut owners = generations.borrow_mut();
            let Some(owner) = owners.get_mut(&id).filter(|g| g.current(&key, &revision)) else {
                return;
            };
            owner.revisions.installed.remove(&key)
        };
        // Both callbacks can release the view or queue another revision.
        // Never hold the registry borrow over either one.
        if let Some(effect) = previous {
            (effect.cleanup)(cx);
            if !generations
                .borrow()
                .get(&id)
                .is_some_and(|g| g.current(&key, &revision))
            {
                return;
            }
        }
        let cleanup = install(cx);
        {
            let mut owners = generations.borrow_mut();
            if let Some(owner) = owners.get_mut(&id).filter(|g| g.current(&key, &revision)) {
                owner.revisions.pending.remove(&key);
                owner
                    .revisions
                    .installed
                    .insert(key, Installed { revision, cleanup });
                return;
            }
        }
        cleanup(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn returning_to_the_installed_app_effect_cancels_a_pending_replacement() {
        let mut revisions = Revisions::default();
        revisions.installed.insert(
            "menu".into(),
            Installed {
                revision: "a".into(),
                cleanup: Box::new(|_| {}),
            },
        );
        assert!(revisions.queue("menu", "b"));
        assert!(!revisions.queue("menu", "b"));
        assert_eq!(revisions.pending["menu"], "b");
        assert!(!revisions.queue("menu", "a"));
        assert!(revisions.pending.is_empty());
        revisions.installed.get_mut("menu").unwrap().revision = "b".into();
        assert!(revisions.queue("menu", "a"));
    }
}
