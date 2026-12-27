use crate::quickjs::ShellRuntime;
use crate::quickjs::elements::arguments::{Argument, Arguments, bridge, slot_index};
use crate::quickjs::modules::host as host_modules;
use crate::runtime::value::Bridged;
use crate::runtime::{CallbackEntry, scope};
use crate::view::spec::{Component, SpecId};
use crate::{ArgumentDescriptor, ArgumentSchema, ComponentArgument, ComponentPayload};
use anyhow::Result;
use rquickjs::{Ctx, Exception, Persistent, Result as JsResult, Value};
use std::collections::HashSet;

const MAX_COMPONENT_ARGUMENT_DEPTH: usize = 32;

const MAX_COMPONENT_ARGUMENT_NODES: usize = 10_000;

#[derive(Default)]
pub(in crate::quickjs) struct ComponentArgumentBudget {
    pub(in crate::quickjs) nodes: usize,
}

pub(in crate::quickjs) fn component_argument_from_js<'js>(
    ctx: &Ctx<'js>,
    value: Value<'js>,
    depth: usize,
    budget: &mut ComponentArgumentBudget,
) -> JsResult<Argument> {
    if depth > MAX_COMPONENT_ARGUMENT_DEPTH {
        return Err(Exception::throw_range(
            ctx,
            "component arguments are nested too deeply",
        ));
    }
    budget.nodes = budget.nodes.checked_add(1).ok_or_else(|| {
        Exception::throw_range(ctx, "component arguments contain too many nested values")
    })?;
    if budget.nodes > MAX_COMPONENT_ARGUMENT_NODES {
        return Err(Exception::throw_range(
            ctx,
            "component arguments contain too many nested values",
        ));
    }
    if let Some(handler) = value.as_function() {
        return Ok(Argument::Handler(Persistent::save(ctx, handler.clone())));
    }
    if let Some(slot) = slot_index(&value) {
        return Ok(Argument::Slot(slot));
    }
    if let Some(array) = value.as_array() {
        let length = host_modules::bridge_array_len(ctx, array)?;
        let mut converted = Vec::with_capacity(length);
        for index in 0..length {
            converted.push(component_argument_from_js(
                ctx,
                array.get(index)?,
                depth + 1,
                budget,
            )?);
        }
        return Ok(Argument::Array(converted));
    }
    if let Some(object) = value.as_object() {
        if let Ok(id) = object.get::<_, u32>("__id") {
            return Ok(Argument::Element(id));
        }
        if let Ok(handle) = object.get::<_, u64>("__handle") {
            return Ok(Argument::Entity(handle));
        }
        if let (Ok(handle), Ok(proof)) = (
            object.get::<_, u64>("__componentStateHandle"),
            object.get::<_, String>("__componentStateProof"),
        ) {
            return Ok(Argument::RetainedState { handle, proof });
        }
    }
    Ok(Argument::Value(bridge(ctx, &value)?))
}

fn schema_name(schema: &ArgumentSchema) -> String {
    match schema {
        ArgumentSchema::String => "a string".into(),
        ArgumentSchema::Number => "a finite number".into(),
        ArgumentSchema::Boolean => "a boolean".into(),
        ArgumentSchema::Element => "an Element".into(),
        ArgumentSchema::Entity(kind) => format!("a {kind} entity"),
        ArgumentSchema::Callback(_) => "a function".into(),
        ArgumentSchema::Enum(values) => values
            .iter()
            .map(|value| format!("`{value}`"))
            .collect::<Vec<_>>()
            .join(", "),
        ArgumentSchema::Array(item) => format!("an array of {}", schema_name(item)),
        ArgumentSchema::Optional(item) => format!("an optional {}", schema_name(item)),
    }
}

fn collect_component_elements(argument: &ComponentArgument, elements: &mut Vec<SpecId>) {
    match argument {
        ComponentArgument::Element(element) => elements.push(*element),
        ComponentArgument::Array(arguments) => {
            for argument in arguments {
                collect_component_elements(argument, elements);
            }
        }
        ComponentArgument::Optional(Some(argument)) => {
            collect_component_elements(argument, elements);
        }
        ComponentArgument::String(_)
        | ComponentArgument::Number(_)
        | ComponentArgument::Boolean(_)
        | ComponentArgument::Entity { .. }
        | ComponentArgument::Callback(_)
        | ComponentArgument::Enum(_)
        | ComponentArgument::Optional(None) => {}
    }
}

impl ShellRuntime {
    fn registered_component_id(&self, id: SpecId) -> Option<crate::ComponentId> {
        let component_id = {
            let arena = self.arena.borrow();
            let Component::Registered(component) = arena.node(id)?.component()? else {
                return None;
            };
            component.id()
        };
        Some(component_id)
    }

    pub(in crate::quickjs) fn warn_deprecated_export(
        &self,
        export: &'static str,
        replacement: &'static str,
        message: &'static str,
    ) {
        if self.warned_deprecated_exports.borrow_mut().insert(export) {
            tracing::warn!(
                "JavaScript component export `{export}` is deprecated; use `{replacement}`. {message}"
            );
        }
    }

    #[cfg(test)]
    pub(crate) fn deprecation_warning_count(&self, export: &str) -> usize {
        usize::from(self.warned_deprecated_exports.borrow().contains(export))
    }

    pub(in crate::quickjs) fn is_registered_component(&self, id: SpecId) -> bool {
        self.registered_component_id(id).is_some()
    }

    pub(in crate::quickjs) fn registered_method_descriptor(
        &self,
        id: SpecId,
        method: &str,
    ) -> Option<crate::MethodDescriptor> {
        let component_id = self.registered_component_id(id)?;
        self.components
            .descriptor(component_id)?
            .methods()
            .iter()
            .find(|descriptor| descriptor.name() == method)
            .cloned()
    }

    fn validate_component_arguments(
        &self,
        ctx: &Ctx<'_>,
        api: &str,
        descriptors: &[ArgumentDescriptor],
        arguments: &Arguments,
    ) -> JsResult<Vec<ComponentArgument>> {
        if arguments.0.len() > descriptors.len() {
            return Err(Exception::throw_type(
                ctx,
                &format!(
                    "{api}(...) expects at most {} argument{}",
                    descriptors.len(),
                    if descriptors.len() == 1 { "" } else { "s" }
                ),
            ));
        }
        descriptors
            .iter()
            .enumerate()
            .map(|(index, descriptor)| {
                let argument = arguments.0.get(index);
                self.validate_component_argument(ctx, api, descriptor, argument)
            })
            .collect()
    }

    pub(in crate::quickjs) fn component_payload_transaction(
        &self,
        ctx: &Ctx<'_>,
        api: &str,
        descriptors: &[ArgumentDescriptor],
        arguments: &Arguments,
        factory: impl FnOnce(&[ComponentArgument]) -> Result<ComponentPayload, String>,
    ) -> JsResult<ComponentPayload> {
        self.flush_component_state_releases();
        let callback_checkpoint = self.callbacks.borrow().checkpoint();
        let result = (|| {
            let arguments = self.validate_component_arguments(ctx, api, descriptors, arguments)?;
            let mut element_ids = Vec::new();
            for argument in &arguments {
                collect_component_elements(argument, &mut element_ids);
            }
            let mut unique = HashSet::with_capacity(element_ids.len());
            if let Some(duplicate) = element_ids
                .iter()
                .copied()
                .find(|element| !unique.insert(*element))
            {
                return Err(Exception::throw_type(
                    ctx,
                    &format!("{api}(...) cannot consume element {duplicate} twice"),
                ));
            }
            let payload =
                factory(&arguments).map_err(|error| Exception::throw_type(ctx, &error))?;
            for element in element_ids {
                self.arena
                    .borrow_mut()
                    .claim(element)
                    .map_err(|error| Exception::throw_type(ctx, &error.to_string()))?;
            }
            Ok(payload)
        })();
        if result.is_err() {
            self.callbacks.borrow_mut().rollback_to(callback_checkpoint);
        }
        self.flush_component_state_releases();
        result
    }

    pub(in crate::quickjs) fn retained_state_transaction(
        &self,
        ctx: &Ctx<'_>,
        descriptor: &crate::StateDescriptor,
        arguments: &Arguments,
    ) -> JsResult<u64> {
        self.flush_component_state_releases();
        let callback_checkpoint = self.callbacks.borrow().checkpoint();
        let result = (|| {
            let arguments = self.validate_component_arguments(
                ctx,
                descriptor.export(),
                descriptor.arguments(),
                arguments,
            )?;
            let state = scope::with_current(|window, cx| {
                descriptor.create(&arguments, window, cx)
            })
            .ok_or_else(|| {
                Exception::throw_type(
                    ctx,
                    "retained component state can only be created during a live Window/App call",
                )
            })?
            .map_err(|error| Exception::throw_type(ctx, &error))?;
            let owner = scope::current_application_generation();
            self.component_states
                .try_borrow_mut()
                .map_err(|_| {
                    Exception::throw_type(ctx, "retained component state is already borrowed")
                })?
                .insert(descriptor.kind(), owner, state)
                .map_err(|error| Exception::throw_range(ctx, &error))
        })();
        if result.is_err() {
            self.callbacks.borrow_mut().rollback_to(callback_checkpoint);
        }
        self.flush_component_state_releases();
        result
    }

    fn validate_component_argument(
        &self,
        ctx: &Ctx<'_>,
        api: &str,
        descriptor: &ArgumentDescriptor,
        argument: Option<&Argument>,
    ) -> JsResult<ComponentArgument> {
        if let ArgumentSchema::Optional(inner) = &descriptor.schema() {
            return match argument {
                None | Some(Argument::Value(Bridged::Nil)) => Ok(ComponentArgument::Optional(None)),
                Some(argument) => self
                    .validate_component_argument_kind(ctx, api, descriptor.name(), inner, argument)
                    .map(|argument| ComponentArgument::Optional(Some(Box::new(argument)))),
            };
        }
        let argument = argument.ok_or_else(|| {
            Exception::throw_type(
                ctx,
                &format!(
                    "{api}({}) expects {}",
                    descriptor.name(),
                    schema_name(descriptor.schema())
                ),
            )
        })?;
        self.validate_component_argument_kind(
            ctx,
            api,
            descriptor.name(),
            descriptor.schema(),
            argument,
        )
    }

    fn validate_component_argument_kind(
        &self,
        ctx: &Ctx<'_>,
        api: &str,
        name: &str,
        schema: &ArgumentSchema,
        argument: &Argument,
    ) -> JsResult<ComponentArgument> {
        let validated = match (schema, argument) {
            (ArgumentSchema::String, Argument::Value(Bridged::Str(value))) => {
                Some(ComponentArgument::String(value.clone()))
            }
            (ArgumentSchema::Number, Argument::Value(Bridged::Number(value)))
                if value.is_finite() =>
            {
                Some(ComponentArgument::Number(*value))
            }
            (ArgumentSchema::Boolean, Argument::Value(Bridged::Bool(value))) => {
                Some(ComponentArgument::Boolean(*value))
            }
            (ArgumentSchema::Element, Argument::Element(id)) => {
                self.arena
                    .borrow()
                    .ensure_claimable(*id)
                    .map_err(|error| Exception::throw_type(ctx, &error.to_string()))?;
                Some(ComponentArgument::Element(*id))
            }
            (ArgumentSchema::Entity(kind), Argument::Entity(handle))
                if self.entities.borrow().kind(*handle) == Some(*kind) =>
            {
                Some(ComponentArgument::Entity {
                    kind,
                    handle: *handle,
                })
            }
            (ArgumentSchema::Entity(kind), Argument::RetainedState { handle, proof }) => {
                let matches = if proof != &self.component_state_proof {
                    false
                } else {
                    self.component_states
                        .try_borrow()
                        .map_err(|_| {
                            Exception::throw_type(
                                ctx,
                                "retained component state is already mutably borrowed",
                            )
                        })?
                        .kind(*handle)
                        == Some(*kind)
                };
                matches.then_some(ComponentArgument::Entity {
                    kind,
                    handle: *handle,
                })
            }
            (ArgumentSchema::Callback(_), Argument::Handler(handler)) => {
                let callback = self.callbacks.borrow_mut().push(CallbackEntry {
                    value: handler.clone(),
                    view: scope::current_view().map(|view| view.downgrade()),
                    application: scope::current_application_generation(),
                    registered_in: scope::current_generation(),
                });
                Some(ComponentArgument::Callback(callback))
            }
            (ArgumentSchema::Enum(values), Argument::Value(Bridged::Str(value)))
                if values.contains(&value.as_str()) =>
            {
                Some(ComponentArgument::Enum(value.clone()))
            }
            (ArgumentSchema::Array(item), Argument::Array(values)) => {
                let mut validated = Vec::with_capacity(values.len());
                for value in values {
                    validated
                        .push(self.validate_component_argument_kind(ctx, api, name, item, value)?);
                }
                Some(ComponentArgument::Array(validated))
            }
            (ArgumentSchema::Optional(inner), value) => Some(ComponentArgument::Optional(Some(
                Box::new(self.validate_component_argument_kind(ctx, api, name, inner, value)?),
            ))),
            _ => None,
        };
        validated.ok_or_else(|| {
            Exception::throw_type(
                ctx,
                &format!("{api}({name}) expects {}", schema_name(schema)),
            )
        })
    }
}
