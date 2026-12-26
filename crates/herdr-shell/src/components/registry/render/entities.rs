use super::super::ComponentArgument;
use super::MaterializeRequest;
use gpui::{App, Window};
use std::any::Any;
use std::marker::PhantomData;
use std::rc::{Rc, Weak};

#[derive(Clone)]
pub struct ComponentEntityRef {
    runtime: Weak<crate::ShellRuntime>,
    kind: &'static str,
    handle: u64,
}

impl ComponentEntityRef {
    pub fn kind(&self) -> &'static str {
        self.kind
    }

    pub fn is_live(&self) -> bool {
        self.runtime
            .upgrade()
            .is_some_and(|runtime| runtime.component_entity_kind(self.handle) == Some(self.kind))
    }
}

/// Opaque authority to update one adapter-owned state value from a GPUI event.
pub struct ComponentState<T: Any> {
    runtime: Weak<crate::ShellRuntime>,
    kind: &'static str,
    handle: u64,
    state: PhantomData<fn() -> T>,
}

impl<T: Any> Clone for ComponentState<T> {
    fn clone(&self) -> Self {
        Self {
            runtime: self.runtime.clone(),
            kind: self.kind,
            handle: self.handle,
            state: PhantomData,
        }
    }
}

impl<T: Any> ComponentState<T> {
    pub fn update<R>(
        &self,
        window: &mut Window,
        cx: &mut App,
        body: impl FnOnce(&mut T, &mut Window, &mut App) -> R,
    ) -> anyhow::Result<R> {
        let runtime = self
            .runtime
            .upgrade()
            .ok_or_else(|| anyhow::anyhow!("retained state runtime has been released"))?;
        runtime.update_component_state(self.handle, self.kind, window, cx, body)
    }
}

impl<'a> MaterializeRequest<'a> {
    /// Reads adapter-owned retained state without allowing render-time mutation.
    pub fn with_state<T: Any, R>(
        &self,
        argument: &ComponentArgument,
        body: impl FnOnce(&T) -> R,
    ) -> anyhow::Result<R> {
        let ComponentArgument::Entity { kind, handle } = argument else {
            anyhow::bail!("component argument is not retained state");
        };
        self.runtime
            .with_component_state::<T, R>(*handle, kind, body)
    }

    /// Returns an opaque capability that may update state later from a GPUI event.
    pub fn state_handle<T: Any>(
        &self,
        argument: &ComponentArgument,
    ) -> anyhow::Result<ComponentState<T>> {
        let ComponentArgument::Entity { kind, handle } = argument else {
            anyhow::bail!("component argument is not retained state");
        };
        self.runtime
            .with_component_state::<T, _>(*handle, kind, |_| ())?;
        Ok(ComponentState {
            runtime: Rc::downgrade(self.runtime),
            kind,
            handle: *handle,
            state: PhantomData,
        })
    }

    pub fn resolve_entity(
        &self,
        argument: &ComponentArgument,
    ) -> anyhow::Result<ComponentEntityRef> {
        let ComponentArgument::Entity { kind, handle } = argument else {
            anyhow::bail!("component argument is not an entity");
        };
        let actual = self
            .runtime
            .component_entity_kind(*handle)
            .ok_or_else(|| anyhow::anyhow!("component entity is no longer live"))?;
        anyhow::ensure!(
            actual == *kind,
            "component entity kind changed from `{kind}` to `{actual}`"
        );
        Ok(ComponentEntityRef {
            runtime: Rc::downgrade(self.runtime),
            kind,
            handle: *handle,
        })
    }
}
