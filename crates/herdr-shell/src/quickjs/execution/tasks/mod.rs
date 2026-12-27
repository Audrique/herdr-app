//! GPUI borrows are valid for one host call. A resumed task enters a fresh
//! scope on the foreground thread and drains promise reactions before leaving.
//! Render continuations run after the snapshot is complete.
//!
//! Tasks keep the policy and application generation from registration, even
//! before a view exists. A view owner is weak. Cancellation releases the JS
//! handles without resolving or rejecting a promise in a retired application.

mod close;
mod foreground;
mod jobs;
mod promises;
mod schedule;
#[cfg(test)]
mod tests;

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    rc::{Rc, Weak},
};

use crate::{
    host::policy::Policy,
    quickjs::{
        ShellRuntime,
        execution::context::{ContextBinding, TaskBinding},
    },
    runtime::{ApplicationGeneration, scope},
    view::ScriptView,
};
use gpui::{Entity, EntityId, WeakEntity};
use rquickjs::{Ctx, Exception, Function, Persistent, Result as JsResult};

pub(in crate::quickjs) use foreground::Host;
pub(in crate::quickjs) use jobs::{
    drain_after_render, drain_jobs_transactionally, drain_runtime_jobs,
};
pub(in crate::quickjs) use promises::{
    ActorCompletion, actor_promise, awaiting, awaiting_cancellable, blocking, blocking_cancellable,
    deferred,
};
pub(in crate::quickjs) use schedule::install;

const MAX_OUTSTANDING_TASKS: usize = 1024;
type TaskId = u64;
type CancelHook = Box<dyn FnOnce()>;

#[derive(Default)]
pub(in crate::quickjs) struct Registry {
    next: Cell<TaskId>,
    closing: RefCell<Option<Vec<close::ClosingPoll>>>,
    active: RefCell<HashMap<TaskId, Rc<Task>>>,
}

/// Nested construction is synchronous. Task IDs increase monotonically within
/// a runtime, so rollback needs no copy of the active set.
pub(in crate::quickjs) struct TaskCheckpoint(TaskId);

impl Registry {
    pub(in crate::quickjs) fn checkpoint(&self) -> TaskCheckpoint {
        TaskCheckpoint(self.next.get())
    }

    pub(in crate::quickjs) fn rollback(&self, checkpoint: TaskCheckpoint) {
        self.cancel_where(|task| task.id >= checkpoint.0);
    }

    /// Persistent functions must be released before their QuickJS runtime drops.
    pub(in crate::quickjs) fn shutdown(&self) {
        self.cancel_where(|_| true);
    }

    fn cancel_where(&self, mut predicate: impl FnMut(&Task) -> bool) {
        let removed = self
            .active
            .borrow_mut()
            .extract_if(|_, task| predicate(task))
            .map(|(_, task)| task)
            .collect::<Vec<_>>();
        // User hooks can cancel related work. Release the entire group and the
        // registry borrow before invoking any of them.
        let hooks: Vec<_> = removed.iter().filter_map(|task| task.release()).collect();
        for hook in hooks {
            hook();
        }
    }
}

impl ShellRuntime {
    #[cfg(test)]
    pub(crate) fn task_count(&self) -> usize {
        self.tasks.active.borrow().len()
    }

    pub(crate) fn cancel_view_tasks(&self, entity_id: EntityId) {
        self.tasks.cancel_where(|task| {
            task.owner
                .as_ref()
                .is_some_and(|owner| owner.entity_id() == entity_id)
        });
    }

    /// Releasing the root also revokes timers and host calls without a view owner.
    pub(crate) fn cancel_policy_tasks(&self, policy: &Rc<Policy>) {
        self.tasks.cancel_where(|task| {
            task.policy
                .borrow()
                .as_ref()
                .is_some_and(|candidate| Rc::ptr_eq(candidate, policy))
        });
    }

    /// Retire one generation. Only a successful reload needs to report which
    /// callbacks the replacement must register again.
    pub(crate) fn cancel_application_tasks(
        &self,
        generation: &Rc<ApplicationGeneration>,
    ) -> BTreeMap<&'static str, usize> {
        generation.retire();
        let mut callbacks = BTreeMap::new();
        self.tasks.cancel_where(|task| {
            let owned = task
                .application
                .as_ref()
                .is_some_and(|candidate| Rc::ptr_eq(candidate, generation));
            if owned && task.callback.borrow().is_some() {
                *callbacks.entry(task.api).or_default() += 1;
            }
            owned
        });
        callbacks
    }
}

struct Task {
    id: TaskId,
    api: &'static str,
    runtime: Weak<ShellRuntime>,
    owner: Option<WeakEntity<ScriptView>>,
    application: Option<Rc<ApplicationGeneration>>,
    // The policy is present exactly while the task is live. A cancelled
    // foreground future may still hold this record after releasing JS values.
    policy: RefCell<Option<Rc<Policy>>>,
    callback: RefCell<Option<Persistent<Function<'static>>>>,
    rejection: RefCell<Option<Persistent<Function<'static>>>>,
    cancellation: RefCell<Option<CancelHook>>,
}

enum Readiness {
    Ready(Option<Entity<ScriptView>>),
    Cancelled,
    OwnerGone,
}

impl Task {
    fn new(
        runtime: &Rc<ShellRuntime>,
        api: &'static str,
        owner: Option<WeakEntity<ScriptView>>,
        callback: Option<Persistent<Function<'static>>>,
    ) -> Self {
        let id = runtime.tasks.next.get();
        runtime.tasks.next.set(id + 1);
        Self {
            id,
            api,
            owner,
            runtime: Rc::downgrade(runtime),
            policy: RefCell::new(Some(scope::policy())),
            application: scope::current_application_generation(),
            callback: RefCell::new(callback),
            rejection: RefCell::new(None),
            cancellation: RefCell::new(None),
        }
    }

    fn for_call(
        ctx: &Ctx<'_>,
        api: &'static str,
        owner: Option<WeakEntity<ScriptView>>,
        callback: Option<Persistent<Function<'static>>>,
    ) -> JsResult<Rc<Self>> {
        let runtime = scope::current_runtime().ok_or_else(|| {
            Exception::throw_type(ctx, &format!("{api} has no owning shell runtime"))
        })?;
        Ok(Rc::new(Self::new(&runtime, api, owner, callback)))
    }

    fn start(self: &Rc<Self>, ctx: &Ctx<'_>) -> JsResult<()> {
        self.register()
            .map_err(|message| Exception::throw_range(ctx, &message))
    }

    fn register(self: &Rc<Self>) -> Result<(), String> {
        let runtime = self
            .runtime
            .upgrade()
            .ok_or("the shell runtime has shut down")?;
        let mut active = runtime.tasks.active.borrow_mut();
        if active.len() >= MAX_OUTSTANDING_TASKS {
            return Err(format!(
                "{} exceeded the per-runtime outstanding host task limit of {MAX_OUTSTANDING_TASKS}",
                self.api
            ));
        }
        active.insert(self.id, self.clone());
        Ok(())
    }

    /// Stop waiting immediately when the owner goes away. A retired
    /// receiver must not consume an event meant for its replacement.
    fn until_cancelled<F: Future>(
        &self,
        work: F,
    ) -> impl Future<Output = Option<F::Output>> + use<F> {
        let (cancel, cancelled) = async_channel::bounded::<()>(1);
        self.cancellation
            .replace(Some(Box::new(move || drop(cancel))));
        smol::future::or(
            async move {
                let _ = cancelled.recv().await;
                None
            },
            async move { Some(work.await) },
        )
    }

    fn remove(&self) -> Option<CancelHook> {
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.tasks.active.borrow_mut().remove(&self.id);
        }
        self.release()
    }

    fn finish(&self) {
        self.remove();
    }

    // A spawned promise can continue running, but cancellation drops its
    // callbacks and prevents any further host delivery.
    fn cancel(&self) {
        if let Some(hook) = self.remove() {
            hook();
        }
    }

    fn is_done(&self) -> bool {
        self.policy.borrow().is_none()
    }

    fn binding(&self) -> ContextBinding {
        ContextBinding::Task(Rc::new(TaskBinding {
            owner: self.owner.clone(),
            application: self.application.as_ref().map(Rc::downgrade),
        }))
    }

    fn readiness(&self) -> Readiness {
        if self.is_done()
            || self
                .application
                .as_ref()
                .is_some_and(|generation| !generation.is_active())
        {
            return Readiness::Cancelled;
        }
        match &self.owner {
            None => Readiness::Ready(None),
            Some(owner) => match owner.upgrade() {
                Some(view) => Readiness::Ready(Some(view)),
                None => Readiness::OwnerGone,
            },
        }
    }

    fn policy(&self) -> Rc<Policy> {
        self.policy
            .borrow()
            .clone()
            .expect("a ready scheduler task must retain its policy")
    }

    fn take_callback(&self) -> Option<Persistent<Function<'static>>> {
        self.callback.borrow_mut().take()
    }

    fn clone_callback(&self) -> Option<Persistent<Function<'static>>> {
        self.callback.borrow().clone()
    }

    fn release(&self) -> Option<CancelHook> {
        self.policy.take();
        self.callback.take();
        self.rejection.take();
        self.cancellation.take()
    }

    fn take_rejection(&self) -> Option<Persistent<Function<'static>>> {
        self.rejection.borrow_mut().take()
    }
}
