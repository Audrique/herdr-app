//! Child views and dock edits share a FIFO. QuickJS holds its context lock
//! during a host call, so creation and updates must wait for the caller to return.
use crate::quickjs::bindings::dock;
use crate::quickjs::execution::tasks;
use crate::quickjs::views::nested_view_needs_call;
use crate::quickjs::{ShellRuntime, ViewType};
use crate::{
    host::policy::Policy,
    runtime::ApplicationGeneration,
    runtime::entities::EntityHandle,
    runtime::scope::{self, ScopePhase},
    view::ScriptView,
};
use anyhow::{Result, anyhow};
use gpui::{App, AppContext as _, Entity, Window};
use rquickjs::{Ctx, Exception, Object, Persistent, Result as JsResult, Value};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    rc::Rc,
};

#[derive(Clone)]
struct Owner {
    application: Option<Rc<ApplicationGeneration>>,
    policy: Rc<Policy>,
}

impl Owner {
    fn same_as(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.policy, &other.policy)
            && match (&self.application, &other.application) {
                (Some(left), Some(right)) => Rc::ptr_eq(left, right),
                (None, None) => true,
                _ => false,
            }
    }

    fn is_current(&self) -> bool {
        let Some(policy) = scope::current_policy() else {
            return false;
        };
        if !Rc::ptr_eq(&self.policy, &policy) {
            return false;
        }
        match (&self.application, scope::current_application_generation()) {
            (Some(expected), Some(current)) => {
                expected.is_active() && Rc::ptr_eq(expected, &current)
            }
            (None, None) => true,
            _ => false,
        }
    }
}

#[derive(Clone)]
struct Alias {
    handle: EntityHandle,
    owner: Owner,
}

struct NestedFlushGuard<'a>(&'a Cell<bool>);

impl Drop for NestedFlushGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

#[derive(Default)]
pub(in crate::quickjs) struct NestedViews {
    pending: RefCell<VecDeque<Operation>>,
    flushing: Cell<bool>,
    creating: RefCell<HashMap<u32, Owner>>,
    aliases: RefCell<HashMap<u32, Alias>>,
    next_token: Cell<u32>,
}

pub(in crate::quickjs) enum Mutation {
    Update(Persistent<Value<'static>>),
    Notify,
    Release,
}

enum Operation {
    Create {
        token: u32,
        owner: Entity<ScriptView>,
        view_type: ViewType,
        policy: Rc<Policy>,
        props: Persistent<Value<'static>>,
    },
    Mutate {
        token: u32,
        owner: Owner,
        action: Mutation,
    },
    EditDock {
        dock: EntityHandle,
        edit: Box<dock::DockEdit>,
        provenance: Owner,
    },
}

impl NestedViews {
    pub(in crate::quickjs) fn checkpoint(&self) -> usize {
        self.pending.borrow().len()
    }

    pub(in crate::quickjs) fn rollback(&self, checkpoint: usize) {
        self.pending.borrow_mut().truncate(checkpoint);
    }

    fn releasing(&self, token: u32) -> bool {
        self.pending.borrow().iter().any(
            |op| matches!(op,Operation::Mutate{token:id,action:Mutation::Release,..} if *id==token),
        )
    }

    fn owner(&self, token: u32) -> Option<Owner> {
        if let Some(alias) = self.aliases.borrow().get(&token) {
            return Some(alias.owner.clone());
        }
        // init() and its continuations can refer to a child before it has a handle.
        if let Some(owner) = self.creating.borrow().get(&token) {
            return Some(owner.clone());
        }
        self.pending.borrow().iter().find_map(|op| match op {
            Operation::Create {
                token: id,
                view_type,
                policy,
                ..
            } if *id == token => Some(Owner {
                application: view_type.application.clone(),
                policy: policy.clone(),
            }),
            _ => None,
        })
    }

    fn register(&self, token: u32, handle: EntityHandle, owner: Owner) {
        self.aliases
            .borrow_mut()
            .insert(token, Alias { handle, owner });
    }

    #[cfg(test)]
    pub(in crate::quickjs) fn register_for_test(
        &self,
        token: u32,
        handle: EntityHandle,
        policy: Rc<Policy>,
        application: Rc<ApplicationGeneration>,
    ) {
        self.register(
            token,
            handle,
            Owner {
                policy,
                application: Some(application),
            },
        );
    }

    #[cfg(test)]
    pub(in crate::quickjs) fn contains(&self, token: u32) -> bool {
        self.aliases.borrow().contains_key(&token)
    }
}

impl ShellRuntime {
    pub(in crate::quickjs) fn purge_released_view_aliases(
        &self,
        release: &crate::runtime::entities::EntityRelease,
    ) {
        self.nested
            .aliases
            .borrow_mut()
            .retain(|_, alias| !release.contains(alias.handle));
    }

    #[cfg(test)]
    pub(crate) fn nested_view_alias_count(&self) -> usize {
        self.nested.aliases.borrow().len()
    }

    pub(in crate::quickjs) fn queue_nested_mutation(
        &self,
        ctx: &Ctx<'_>,
        token: u32,
        action: Mutation,
    ) -> JsResult<bool> {
        let message = match action {
            Mutation::Update(_) => "this Entity has been released and can no longer be updated",
            Mutation::Notify => {
                "cx.notify(entity) expects a live Entity from the current application"
            }
            Mutation::Release => "this Entity has been released and can no longer be released",
        };
        // Check the application before probing liveness. A foreign caller cannot
        // distinguish a dead child or invalidate its owner's alias.
        let owner = self
            .nested
            .owner(token)
            .filter(Owner::is_current)
            .ok_or_else(|| Exception::throw_type(ctx, message))?;
        let gone = self
            .nested
            .aliases
            .borrow()
            .get(&token)
            .is_some_and(|alias| self.entities().view(alias.handle).is_none());
        if gone {
            self.nested.aliases.borrow_mut().remove(&token);
        }
        if gone || self.nested.releasing(token) {
            return if matches!(action, Mutation::Release) {
                Ok(false)
            } else {
                Err(Exception::throw_type(ctx, message))
            };
        }
        self.nested
            .pending
            .borrow_mut()
            .push_back(Operation::Mutate {
                token,
                owner,
                action,
            });
        Ok(true)
    }

    pub(in crate::quickjs) fn flush_pending_nested_views(
        self: &Rc<Self>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<()> {
        if self.nested.flushing.replace(true) {
            return Ok(());
        }
        let _flush_guard = NestedFlushGuard(&self.nested.flushing);
        loop {
            let Some(operation) = self.nested.pending.borrow_mut().pop_front() else {
                return Ok(());
            };
            if let Err(error) = self.apply_nested(operation, window, cx) {
                self.nested.pending.borrow_mut().clear();
                return Err(error);
            }
        }
    }

    fn apply_nested(
        self: &Rc<Self>,
        operation: Operation,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<()> {
        match operation {
            Operation::Create {
                token,
                owner,
                view_type,
                policy,
                props,
            } => {
                let provenance = Owner {
                    application: view_type.application.clone(),
                    policy: policy.clone(),
                };
                if !provenance.is_current() {
                    anyhow::bail!(
                        "this Entity creation does not belong to the current application"
                    );
                }
                self.nested
                    .creating
                    .borrow_mut()
                    .insert(token, provenance.clone());
                let (_owner_scope, _) = scope::enter_with_application(
                    self,
                    window,
                    cx,
                    ScopePhase::Event,
                    Some(owner),
                    policy.clone(),
                    view_type.application.clone(),
                );
                let handle =
                    self.instantiate_nested_view(&view_type, policy, Some(props), window, cx);
                self.nested.creating.borrow_mut().remove(&token);
                let handle = handle?;
                self.nested.register(token, handle, provenance);
                Ok(())
            }
            Operation::EditDock {
                dock,
                edit,
                provenance,
            } => {
                if !provenance.is_current() {
                    anyhow::bail!("this dock edit does not belong to the current application");
                }
                let (_scope, _) = scope::enter_with_application(
                    self,
                    window,
                    cx,
                    ScopePhase::Event,
                    scope::current_view(),
                    provenance.policy.clone(),
                    provenance.application.clone(),
                );
                dock::apply_edit(self, dock, *edit, window, cx)
            }

            Operation::Mutate {
                token,
                owner,
                action,
            } => {
                if !owner.is_current() {
                    anyhow::bail!("this Entity does not belong to the current application");
                }
                let expired = || match action {
                    Mutation::Update(_) => anyhow!("this Entity was released before its update"),
                    Mutation::Notify => anyhow!("this Entity was released before its notification"),
                    Mutation::Release => {
                        anyhow!("this Entity was released before its release operation")
                    }
                };
                let handle = self
                    .nested
                    .aliases
                    .borrow()
                    .get(&token)
                    .filter(|alias| alias.owner.same_as(&owner))
                    .map(|alias| alias.handle)
                    .ok_or_else(expired)?;
                match action {
                    Mutation::Update(props) => self.update_nested_view(handle, props, window, cx),
                    Mutation::Notify => {
                        let view = self.entities().view(handle).ok_or_else(expired)?;
                        view.update(cx, |view, cx| view.refresh(cx));
                        Ok(())
                    }
                    Mutation::Release => {
                        self.nested.aliases.borrow_mut().remove(&token);
                        self.release_view_handle(handle, cx)
                            .then_some(())
                            .ok_or_else(expired)
                    }
                }
            }
        }
    }

    // JS gets a token immediately. Its final handle exists only after init succeeds.
    pub(in crate::quickjs) fn queue_nested_view_creation(
        &self,
        ctx: &Ctx<'_>,
        class: Persistent<Object<'static>>,
        props: Persistent<Value<'static>>,
    ) -> JsResult<u32> {
        let parent = scope::current_view().ok_or_else(|| {
            Exception::throw_type(
                ctx,
                "cx.new(Class, props) needs a current script view; call it from a \
                 view's init(), event handler or task",
            )
        })?;
        let (parent_object, policy) = scope::with_current_app(|cx| {
            let parent = parent.read(cx);
            (parent.object().clone(), parent.policy())
        })
        .ok_or_else(|| nested_view_needs_call(ctx, "cx.new(Class, props)"))?;
        let provenance = self
            .initializing_views
            .borrow()
            .last()
            .cloned()
            .unwrap_or(parent_object);
        let application =
            scope::current_application_generation().or_else(|| provenance.application_generation());
        let token = self.nested.next_token.get();
        let next = token.checked_add(1).ok_or_else(|| {
            Exception::throw_range(ctx, "the nested Entity token space is exhausted")
        })?;
        self.nested.next_token.set(next);
        self.nested
            .pending
            .borrow_mut()
            .push_back(Operation::Create {
                token,
                owner: parent,
                view_type: ViewType {
                    value: class,
                    module_lease: provenance.module_lease.clone(),
                    application,
                },
                policy,
                props,
            });
        Ok(token)
    }

    pub(in crate::quickjs) fn queue_dock_edit(
        &self,
        ctx: &Ctx<'_>,
        dock: EntityHandle,
        edit: dock::DockEdit,
        api: &str,
    ) -> JsResult<()> {
        let policy = scope::current_policy().ok_or_else(|| nested_view_needs_call(ctx, api))?;
        let provenance = Owner {
            application: scope::current_application_generation(),
            policy,
        };
        self.nested
            .pending
            .borrow_mut()
            .push_back(Operation::EditDock {
                dock,
                edit: Box::new(edit),
                provenance,
            });
        Ok(())
    }

    pub(in crate::quickjs) fn nested_view_for_mount(&self, token: u32) -> Option<EntityHandle> {
        if self.nested.releasing(token) {
            return None;
        }
        self.nested_view_for_token(token)
    }

    pub(in crate::quickjs) fn nested_view_for_token(&self, token: u32) -> Option<EntityHandle> {
        self.nested
            .aliases
            .borrow()
            .get(&token)
            .filter(|alias| alias.owner.is_current())
            .map(|alias| alias.handle)
    }

    /// Install the handle before init so new tasks and callbacks belong to
    /// the child. Failed initialization retires only that child's resources.
    pub(crate) fn instantiate_nested_view(
        self: &Rc<Self>,
        view_type: &ViewType,
        policy: Rc<crate::host::policy::Policy>,
        initial_props: Option<Persistent<Value<'static>>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<EntityHandle> {
        // Establish an empty queue boundary while the caller's scope is still
        // installed. Otherwise an older parent reaction would be executed by
        // the child-init drain and acquire the child's ownership/authority.
        tasks::drain_jobs_transactionally(self, window, cx)?;
        let entity_checkpoint = { self.entities().checkpoint() };
        let task_checkpoint = tasks::checkpoint_runtime_tasks(self);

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
        let constructed = self.construct(view_type);
        let construction_jobs = tasks::drain_jobs_transactionally(self, window, cx);
        drop(construct_scope);
        let object = match construction_jobs.and(constructed) {
            Ok(object) => object,
            Err(error) => {
                self.rollback_retained_since(entity_checkpoint, task_checkpoint, cx);
                return Err(error);
            }
        };

        let view =
            cx.new(|cx| ScriptView::nested(self.clone(), object, policy.clone(), cx.entity_id()));
        let handle = match self
            .entities()
            .create_view(view.clone(), application.clone(), self)
        {
            Ok(handle) => handle,
            Err(_) => {
                self.rollback_retained_since(entity_checkpoint, task_checkpoint, cx);
                anyhow::bail!(
                    "the application reached gpui-shell's retained entity limit; release unused \
                     handles"
                );
            }
        };
        let object = view.read(cx).object().clone();

        let (_initialize_scope, _) = scope::enter_with_application(
            self,
            window,
            cx,
            ScopePhase::Event,
            Some(view.clone()),
            policy,
            application,
        );
        let initialized = self.initialize(&object, initial_props);
        let nested = self.flush_pending_nested_views(window, cx);
        // Drain init continuations before rollback can retire their child.
        let init_jobs = tasks::drain_jobs_transactionally(self, window, cx);
        if let Err(error) = initialized.and(nested).and(init_jobs) {
            tasks::rollback_runtime_tasks(task_checkpoint);
            let released = self.release_view_handle(handle, cx);
            debug_assert!(released, "the candidate child handle must still be live");
            let residual = { self.entities().rollback(entity_checkpoint) };
            self.purge_released_view_aliases(&residual);
            residual.retire(cx);
            return Err(error);
        }
        Ok(handle)
    }

    /// Refresh only after all update jobs succeed. Rollback restores ordinary
    /// properties whose descriptors still permit it. It cannot restore private
    /// JS state or previously released native handles.
    fn update_nested_view(
        self: &Rc<Self>,
        handle: EntityHandle,
        props: Persistent<Value<'static>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<()> {
        tasks::drain_jobs_transactionally(self, window, cx)?;
        // End the store borrow before update or any continuation can re-enter
        // JavaScript.
        let view = { self.entities().view(handle) }
            .ok_or_else(|| anyhow!("this Entity has been released and cannot be updated"))?;
        let (object, policy, application) = {
            let child = view.read(cx);
            (
                child.object().clone(),
                child.policy(),
                child.application_generation(),
            )
        };
        // A checkpoint walks the entire reachable object graph. Skip views without update().
        let state_checkpoint = self.checkpoint_view_object_if_updatable(&object)?;
        let entity_checkpoint = { self.entities().checkpoint() };
        let task_checkpoint = tasks::checkpoint_runtime_tasks(self);
        let (event_scope, _) = scope::enter_with_application(
            self,
            window,
            cx,
            ScopePhase::Event,
            Some(view.clone()),
            policy,
            application,
        );
        let updated = self.with_js(|ctx| {
            let props = props.restore(ctx)?;
            self.update_in_context(ctx, &object, props)
        });
        let update_jobs = tasks::drain_jobs_transactionally(self, window, cx);
        drop(event_scope);
        match update_jobs.and(updated) {
            Ok(()) => {
                view.update(cx, |view, cx| view.refresh(cx));
                Ok(())
            }
            Err(error) => {
                let restored = match state_checkpoint {
                    Some(checkpoint) => self.restore_view_object(checkpoint),
                    None => Ok(()),
                };
                self.rollback_retained_since(entity_checkpoint, task_checkpoint, cx);
                if let Err(restore) = restored {
                    return Err(error.context(format!("failed to restore child state: {restore}")));
                }
                Err(error)
            }
        }
    }
}
