use super::super::{ArgumentDescriptor, ArgumentSchema, RegistryError};
use super::is_javascript_identifier;
use std::collections::HashSet;

/// The enum literals an argument list declares, at any nesting depth.
pub(super) fn declared_enum_literals(arguments: &[ArgumentDescriptor]) -> Vec<&'static str> {
    fn walk(schema: &ArgumentSchema, out: &mut Vec<&'static str>) {
        match schema {
            ArgumentSchema::Enum(values) => out.extend_from_slice(values),
            ArgumentSchema::Array(item) | ArgumentSchema::Optional(item) => walk(item, out),
            _ => {}
        }
    }
    let mut literals = Vec::new();
    for argument in arguments {
        walk(argument.schema(), &mut literals);
    }
    literals
}

pub(super) fn validate_arguments(
    component: &'static str,
    callable: &'static str,
    arguments: &[ArgumentDescriptor],
) -> Result<(), RegistryError> {
    let mut saw_optional = false;
    let mut names = HashSet::new();
    for argument in arguments {
        if !is_javascript_identifier(argument.name()) {
            return Err(RegistryError::InvalidArgument {
                component,
                callable,
                argument: argument.name(),
            });
        }
        if !names.insert(argument.name()) {
            return Err(RegistryError::DuplicateArgument {
                component,
                callable,
                argument: argument.name(),
            });
        }
        if let Err(reason) = validate_argument_schema(argument.schema(), true) {
            return Err(RegistryError::InvalidArgumentSchema {
                component,
                callable,
                argument: argument.name(),
                reason,
            });
        }
        if matches!(argument.schema(), ArgumentSchema::Optional(_)) {
            saw_optional = true;
        } else if saw_optional {
            return Err(RegistryError::RequiredArgumentAfterOptional {
                component,
                callable,
                argument: argument.name(),
            });
        }
    }
    Ok(())
}

fn validate_argument_schema(schema: &ArgumentSchema, top_level: bool) -> Result<(), &'static str> {
    match schema {
        ArgumentSchema::String
        | ArgumentSchema::Number
        | ArgumentSchema::Boolean
        | ArgumentSchema::Element => Ok(()),
        ArgumentSchema::Entity(kind) if kind.trim().is_empty() => {
            Err("entity kind must not be empty")
        }
        ArgumentSchema::Entity(_) => Ok(()),
        ArgumentSchema::Callback(signature) if signature.trim().is_empty() => {
            Err("callback signature must not be empty")
        }
        ArgumentSchema::Callback(_) => Ok(()),
        ArgumentSchema::Enum([]) => Err("enum must contain at least one literal"),
        ArgumentSchema::Enum(values) if values.iter().any(|value| value.is_empty()) => {
            Err("enum literals must not be empty")
        }
        ArgumentSchema::Enum(values) => {
            let mut unique = HashSet::with_capacity(values.len());
            if values.iter().all(|value| unique.insert(*value)) {
                Ok(())
            } else {
                Err("enum literals must be unique")
            }
        }
        ArgumentSchema::Array(item) => validate_argument_schema(item, false),
        ArgumentSchema::Optional(_) if !top_level => {
            Err("optional schemas are only valid for top-level arguments")
        }
        ArgumentSchema::Optional(item) => validate_argument_schema(item, false),
    }
}
