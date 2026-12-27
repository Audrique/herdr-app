//! Register complete component contracts before exposing an immutable catalog to QuickJS.
mod descriptors;
mod effects;
mod errors;
mod exports;
mod render;
mod retained;
#[cfg(test)]
mod tests;
mod validation;

pub use descriptors::{
    ArgumentDescriptor, ArgumentSchema, ComponentArgument, ComponentCallbackArgument,
    ComponentDataValue, ComponentDelegateSnapshot, ComponentDescriptor, ComponentMaterializer,
    ComponentPayload, ConstructorDescriptor, MethodDescriptor, StateDescriptor,
    StateMethodDescriptor,
};
pub(crate) use descriptors::{ComponentCallbackValue, RecordedComponentMethod};
pub(crate) use effects::AppEffects;
pub use effects::ComponentAppEffects;
pub use errors::RegistryError;
#[cfg(test)]
pub(crate) use render::ComponentState;
pub(crate) use render::{Children, MaterializeRequestInit, SlotSpecs, Slots};
pub use render::{
    ComponentCallback, ComponentDataCallback, ComponentElementCallback, ComponentElementFactory,
    MaterializeRequest,
};
#[cfg(test)]
pub(crate) use retained::MAX_RETAINED_COMPONENT_STATES;
pub(crate) use retained::RetainedStateStore;

use std::collections::HashSet;
use std::sync::Arc;

pub const COMPONENT_REGISTRY_API_VERSION: u32 = 1;

/// Default JavaScript module for registered components.
pub const DEFAULT_COMPONENT_MODULE: &str = "gpui-component";

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ComponentId(u32);

impl ComponentId {
    pub fn as_u32(self) -> u32 {
        self.0
    }
}

/// Module names the runtime answers to itself. A component catalog may not
/// claim one: the runtime's resolvers run first.
const RUNTIME_MODULE_SPECIFIERS: &[&str] =
    &["gpui-kit", "gpui", "gpui-base", "gpui-shell", "gpui-fps"];

/// Native behaviors a registered component must explicitly declare.
pub(crate) const REGISTERED_COMMON_BEHAVIORS: [&str; 3] = ["disabled", "selected", "on_click"];

/// These methods run before descriptor dispatch. Registration and the installed
/// prototype must agree on every value a component can receive.
pub(crate) const ELEMENT_METHOD_VALUES: &[(&str, &[&str])] = &[
    ("anchor", &crate::materialize::ANCHOR_NAMES),
    ("axis", &["horizontal", "vertical"]),
    ("mode", &["scrolling", "hover", "always"]),
    (
        "mouse_button",
        &["left", "right", "middle", "back", "forward"],
    ),
];

pub struct ComponentRegistry {
    module_specifier: &'static str,
    descriptors: Vec<Arc<ComponentDescriptor>>,
    names: HashSet<&'static str>,
    exports: HashSet<&'static str>,
    states: Vec<Arc<StateDescriptor>>,
    state_kinds: HashSet<&'static str>,
}

impl ComponentRegistry {
    /// The module name must be distinct from built-ins, which resolve first.
    pub fn new(api_version: u32, module_specifier: &'static str) -> Result<Self, RegistryError> {
        if api_version != COMPONENT_REGISTRY_API_VERSION {
            return Err(RegistryError::IncompatibleApiVersion {
                expected: COMPONENT_REGISTRY_API_VERSION,
                actual: api_version,
            });
        }
        if module_specifier.trim().is_empty()
            || RUNTIME_MODULE_SPECIFIERS.contains(&module_specifier)
        {
            return Err(RegistryError::InvalidModuleSpecifier(module_specifier));
        }

        Ok(Self {
            module_specifier,
            descriptors: Vec::new(),
            names: HashSet::new(),
            exports: HashSet::new(),
            states: Vec::new(),
            state_kinds: HashSet::new(),
        })
    }

    pub fn register(
        &mut self,
        descriptor: ComponentDescriptor,
    ) -> Result<ComponentId, RegistryError> {
        self.validate_component(&descriptor)?;
        let id = ComponentId(self.descriptors.len() as u32);
        self.names.insert(descriptor.name());
        self.exports
            .extend(descriptor.constructors().iter().map(|entry| entry.export()));
        self.descriptors.push(Arc::new(descriptor));
        Ok(id)
    }

    pub fn register_state(&mut self, descriptor: StateDescriptor) -> Result<(), RegistryError> {
        self.validate_state(&descriptor)?;
        self.exports.insert(descriptor.export());
        self.state_kinds.insert(descriptor.kind());
        self.states.push(Arc::new(descriptor));
        Ok(())
    }

    pub fn freeze(self) -> FrozenComponentRegistry {
        FrozenComponentRegistry {
            module_specifier: Some(self.module_specifier),
            descriptors: self.descriptors.into(),
            states: self.states.into(),
        }
    }
}

#[derive(Clone, Default)]
pub struct FrozenComponentRegistry {
    /// `None` for the empty catalog the bare runtime ships, which declares no
    /// module at all rather than an empty one.
    module_specifier: Option<&'static str>,
    descriptors: Arc<[Arc<ComponentDescriptor>]>,
    states: Arc<[Arc<StateDescriptor>]>,
}

impl FrozenComponentRegistry {
    /// The specifier a script imports this catalog's components from.
    pub fn module_specifier(&self) -> Option<&'static str> {
        self.module_specifier
    }

    pub fn descriptors(&self) -> impl ExactSizeIterator<Item = &ComponentDescriptor> {
        self.descriptors.iter().map(Arc::as_ref)
    }

    pub fn descriptor(&self, id: ComponentId) -> Option<&ComponentDescriptor> {
        self.descriptors.get(id.0 as usize).map(Arc::as_ref)
    }

    pub fn states(&self) -> impl ExactSizeIterator<Item = &StateDescriptor> {
        self.states.iter().map(Arc::as_ref)
    }

    pub(crate) fn registered(
        &self,
    ) -> impl ExactSizeIterator<Item = (ComponentId, &ComponentDescriptor)> {
        self.descriptors
            .iter()
            .enumerate()
            .map(|(index, descriptor)| (ComponentId(index as u32), descriptor.as_ref()))
    }
}
