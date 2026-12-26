mod effects;
#[cfg(test)]
mod tests;

use super::super::{
    ComponentArgument, ComponentCallbackArgument, ComponentCallbackValue, ComponentDataValue,
    ComponentDelegateSnapshot,
};
use super::{ActiveCall, MaterializeRequest};
use gpui::{AnyElement, App, ClickEvent, Window};
use std::cell::Cell;
use std::rc::{Rc, Weak};

#[derive(Clone)]
pub struct ComponentCallback {
    runtime: Weak<crate::ShellRuntime>,
    id: u64,
}

#[derive(Clone)]
pub struct ComponentDataCallback {
    callback: ComponentCallback,
    active: Rc<Cell<bool>>,
}

#[derive(Clone)]
pub struct ComponentElementCallback {
    callback: ComponentCallback,
    active: Rc<Cell<bool>>,
}

impl ComponentDataCallback {
    #[cfg(test)]
    pub(crate) fn from_runtime(runtime: &Rc<crate::ShellRuntime>, id: u64) -> Self {
        Self::from_callback(ComponentCallback::from_runtime(runtime, id))
    }

    fn from_callback(callback: ComponentCallback) -> Self {
        Self {
            callback,
            active: Rc::new(Cell::new(false)),
        }
    }
    pub fn snapshot_with(
        &self,
        arguments: &[ComponentCallbackArgument],
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<ComponentDataValue> {
        let _call = ActiveCall::enter(&self.active, "component data callback is already running")?;
        let runtime = self.callback.runtime()?;
        runtime.dispatch_component_data_callback(self.callback.id, arguments, window, cx)
    }

    pub fn snapshot_rows_with(
        &self,
        arguments: &[ComponentCallbackArgument],
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<ComponentDelegateSnapshot> {
        match self.snapshot_with(arguments, window, cx)? {
            ComponentDataValue::Array(rows) => Ok(ComponentDelegateSnapshot::new(rows)),
            _ => anyhow::bail!("component delegate snapshot callback must return an array of rows"),
        }
    }
}

impl ComponentElementCallback {
    pub(crate) fn from_runtime(runtime: &Rc<crate::ShellRuntime>, id: u64) -> Self {
        Self::from_callback(ComponentCallback::from_runtime(runtime, id))
    }

    fn from_callback(callback: ComponentCallback) -> Self {
        Self {
            callback,
            active: Rc::new(Cell::new(false)),
        }
    }
    pub fn build_with(
        &self,
        arguments: &[ComponentCallbackArgument],
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Option<AnyElement>> {
        let _call = ActiveCall::enter(
            &self.active,
            "component element callback is already running",
        )?;
        let runtime = self.callback.runtime()?;
        runtime.dispatch_component_element_callback(self.callback.id, arguments, window, cx)
    }

    pub fn build_data_with(
        &self,
        arguments: &[ComponentDataValue],
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Option<AnyElement>> {
        let _call = ActiveCall::enter(
            &self.active,
            "component element callback is already running",
        )?;
        let runtime = self.callback.runtime()?;
        runtime.dispatch_component_element_data_callback(self.callback.id, arguments, window, cx)
    }
    /// Build a frame-owned inline subtree whose child callbacks retire with that frame.
    pub fn build_interactive_data_with(
        &self,
        arguments: &[ComponentDataValue],
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Option<AnyElement>> {
        let _call = ActiveCall::enter(
            &self.active,
            "component element callback is already running",
        )?;
        let runtime = self.callback.runtime()?;
        runtime.dispatch_inline_element_data(self.callback.id, arguments, true, window, cx)
    }
}

#[derive(Clone)]
pub struct ComponentClickCallback {
    runtime: Weak<crate::ShellRuntime>,
    id: crate::view::spec::CallbackId,
}

impl ComponentClickCallback {
    pub fn invoke(&self, event: &ClickEvent, window: &mut Window, cx: &mut App) {
        let Some(runtime) = self.runtime.upgrade() else {
            tracing::debug!("component click callback runtime has been released");
            return;
        };
        runtime.dispatch_click(self.id, event, window, cx);
    }
}

impl ComponentCallback {
    fn runtime(&self) -> anyhow::Result<Rc<crate::ShellRuntime>> {
        self.runtime
            .upgrade()
            .ok_or_else(|| anyhow::anyhow!("component callback runtime has been released"))
    }

    pub(crate) fn from_runtime(runtime: &Rc<crate::ShellRuntime>, id: u64) -> Self {
        Self {
            runtime: Rc::downgrade(runtime),
            id,
        }
    }

    pub fn invoke(&self, window: &mut Window, cx: &mut App) -> anyhow::Result<()> {
        self.invoke_with(&[], window, cx)
    }

    pub fn invoke_with(
        &self,
        arguments: &[ComponentCallbackArgument],
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<()> {
        self.invoke_value_with(arguments, window, cx).map(|_| ())
    }

    pub fn invoke_value_with(
        &self,
        arguments: &[ComponentCallbackArgument],
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<ComponentCallbackValue> {
        let runtime = self.runtime()?;
        runtime.dispatch_component_callback_value(self.id, arguments, window, cx)
    }

    /// Invokes the script callback and reports any failure through the shell's
    /// tracing subscriber.
    ///
    /// GPUI event closures cannot return an error. Adapters should use this
    /// entry point instead of discarding the [`Result`] from [`Self::invoke_with`].
    pub fn invoke_data_with(
        &self,
        arguments: &[ComponentDataValue],
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<()> {
        let runtime = self.runtime()?;
        runtime
            .dispatch_component_event_data(self.id, arguments, window, cx)
            .map(|_| ())
    }

    pub fn invoke_and_report_with(
        &self,
        context: &str,
        arguments: &[ComponentCallbackArgument],
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Err(error) = self.invoke_with(arguments, window, cx) {
            tracing::error!("{context}: {error:#}");
        }
    }
}

impl<'a> MaterializeRequest<'a> {
    pub fn on_click(&self) -> Option<ComponentClickCallback> {
        self.on_click.map(|id| ComponentClickCallback {
            runtime: Rc::downgrade(self.runtime),
            id,
        })
    }

    pub fn resolve_callback(
        &self,
        argument: &ComponentArgument,
    ) -> anyhow::Result<ComponentCallback> {
        let ComponentArgument::Callback(callback) = argument else {
            anyhow::bail!("component argument is not a callback");
        };
        Ok(ComponentCallback::from_runtime(self.runtime, *callback))
    }

    pub fn resolve_data_callback(
        &self,
        argument: &ComponentArgument,
    ) -> anyhow::Result<ComponentDataCallback> {
        Ok(ComponentDataCallback::from_callback(
            self.resolve_callback(argument)?,
        ))
    }

    pub fn resolve_element_callback(
        &self,
        argument: &ComponentArgument,
    ) -> anyhow::Result<ComponentElementCallback> {
        Ok(ComponentElementCallback::from_callback(
            self.resolve_callback(argument)?,
        ))
    }
}
