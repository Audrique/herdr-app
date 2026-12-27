//! Check the entire descriptor before publishing any names to the catalog.
mod arguments;
mod identifiers;

use super::{
    ComponentDescriptor, ComponentRegistry, ELEMENT_METHOD_VALUES, RegistryError, StateDescriptor,
};
use arguments::{declared_enum_literals, validate_arguments};
use identifiers::is_javascript_identifier;
use std::collections::HashSet;

impl ComponentRegistry {
    pub(super) fn validate_component(
        &self,
        descriptor: &ComponentDescriptor,
    ) -> Result<(), RegistryError> {
        if self.names.contains(descriptor.name()) {
            return Err(RegistryError::DuplicateComponent(descriptor.name()));
        }
        if !is_javascript_identifier(descriptor.name()) {
            return Err(RegistryError::InvalidComponent(descriptor.name()));
        }
        if descriptor.constructors().is_empty() {
            return Err(RegistryError::EmptyConstructorList(descriptor.name()));
        }
        validate_methods(descriptor)?;
        self.validate_exports(descriptor)
    }

    fn validate_exports(&self, descriptor: &ComponentDescriptor) -> Result<(), RegistryError> {
        let mut descriptor_exports = HashSet::new();
        for constructor in descriptor.constructors() {
            if !is_javascript_identifier(constructor.export()) {
                return Err(RegistryError::InvalidExport(constructor.export()));
            }
            validate_arguments(
                descriptor.name(),
                constructor.export(),
                constructor.arguments(),
            )?;
            if !descriptor_exports.insert(constructor.export())
                || self.exports.contains(constructor.export())
            {
                return Err(RegistryError::DuplicateExport(constructor.export()));
            }
        }
        for constructor in descriptor.constructors() {
            if let Some(deprecation) = constructor.deprecation()
                && (deprecation.replacement() == constructor.export()
                    || !descriptor_exports.contains(deprecation.replacement()))
            {
                return Err(RegistryError::InvalidDeprecationReplacement {
                    component: descriptor.name(),
                    export: constructor.export(),
                    replacement: deprecation.replacement(),
                });
            }
        }
        Ok(())
    }

    pub(super) fn validate_state(&self, descriptor: &StateDescriptor) -> Result<(), RegistryError> {
        if !is_javascript_identifier(descriptor.export()) {
            return Err(RegistryError::InvalidExport(descriptor.export()));
        }
        if !is_javascript_identifier(descriptor.kind()) {
            return Err(RegistryError::InvalidStateKind(descriptor.kind()));
        }
        if self.exports.contains(descriptor.export()) {
            return Err(RegistryError::DuplicateExport(descriptor.export()));
        }
        if self.state_kinds.contains(descriptor.kind()) {
            return Err(RegistryError::DuplicateStateKind(descriptor.kind()));
        }
        let mut method_names = HashSet::new();
        for method in descriptor.methods() {
            if !is_javascript_identifier(method.name()) || !method_names.insert(method.name()) {
                return Err(RegistryError::InvalidMethod {
                    component: descriptor.kind(),
                    method: method.name(),
                });
            }
        }
        validate_arguments(
            descriptor.kind(),
            descriptor.export(),
            descriptor.arguments(),
        )
    }
}

fn validate_methods(descriptor: &ComponentDescriptor) -> Result<(), RegistryError> {
    let mut methods = HashSet::new();
    for method in descriptor.methods() {
        if !is_javascript_identifier(method.name()) {
            return Err(RegistryError::InvalidMethod {
                component: descriptor.name(),
                method: method.name(),
            });
        }
        if !methods.insert(method.name()) {
            return Err(RegistryError::DuplicateMethod {
                component: descriptor.name(),
                method: method.name(),
            });
        }
        if let Some((_, accepted)) = ELEMENT_METHOD_VALUES
            .iter()
            .find(|(name, _)| *name == method.name())
            && let Some(literal) = declared_enum_literals(method.arguments())
                .into_iter()
                .find(|literal| !accepted.contains(literal))
        {
            return Err(RegistryError::UnreachableMethodVocabulary {
                component: descriptor.name(),
                method: method.name(),
                literal,
            });
        }
        // Each method becomes a public editor declaration.
        if method.documentation().is_none() {
            return Err(RegistryError::UndocumentedMethod {
                component: descriptor.name(),
                method: method.name(),
            });
        }
        validate_arguments(descriptor.name(), method.name(), method.arguments())?;
    }
    Ok(())
}
