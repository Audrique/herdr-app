use super::arguments::{ArgumentDescriptor, ComponentArgument, ComponentPayload};
use std::fmt;
use std::sync::Arc;

type PayloadFactory =
    dyn Fn(&[ComponentArgument]) -> Result<ComponentPayload, String> + Send + Sync + 'static;

/// Why a constructor export should no longer be used, and what replaces it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeprecationDescriptor {
    replacement: &'static str,
    message: &'static str,
}

impl DeprecationDescriptor {
    pub fn replacement(&self) -> &'static str {
        self.replacement
    }

    pub fn message(&self) -> &'static str {
        self.message
    }
}

#[derive(Clone)]
pub struct ConstructorDescriptor {
    export: &'static str,
    arguments: Vec<ArgumentDescriptor>,
    deprecation: Option<DeprecationDescriptor>,
    factory: Arc<PayloadFactory>,
}

impl ConstructorDescriptor {
    pub fn new(
        export: &'static str,
        arguments: Vec<ArgumentDescriptor>,
        factory: impl Fn(&[ComponentArgument]) -> Result<ComponentPayload, String>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            export,
            arguments,
            deprecation: None,
            factory: Arc::new(factory),
        }
    }

    pub fn with_deprecation(mut self, replacement: &'static str, message: &'static str) -> Self {
        self.deprecation = Some(DeprecationDescriptor {
            replacement,
            message,
        });
        self
    }

    pub fn export(&self) -> &'static str {
        self.export
    }

    pub fn arguments(&self) -> &[ArgumentDescriptor] {
        &self.arguments
    }

    pub fn deprecation(&self) -> Option<&DeprecationDescriptor> {
        self.deprecation.as_ref()
    }

    pub(crate) fn payload(
        &self,
        arguments: &[ComponentArgument],
    ) -> Result<ComponentPayload, String> {
        (self.factory)(arguments)
    }
}

impl fmt::Debug for ConstructorDescriptor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ConstructorDescriptor")
            .field("export", &self.export)
            .field("arguments", &self.arguments)
            .field("deprecation", &self.deprecation)
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub struct MethodDescriptor {
    name: &'static str,
    arguments: Vec<ArgumentDescriptor>,
    documentation: Option<&'static str>,
    recorder: Arc<PayloadFactory>,
}

impl MethodDescriptor {
    pub fn new(
        name: &'static str,
        arguments: Vec<ArgumentDescriptor>,
        recorder: impl Fn(&[ComponentArgument]) -> Result<ComponentPayload, String>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            name,
            arguments,
            documentation: None,
            recorder: Arc::new(recorder),
        }
    }

    pub fn with_documentation(mut self, documentation: &'static str) -> Self {
        self.documentation = Some(documentation);
        self
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn arguments(&self) -> &[ArgumentDescriptor] {
        &self.arguments
    }

    pub fn documentation(&self) -> Option<&'static str> {
        self.documentation
    }

    pub(crate) fn record(
        &self,
        arguments: &[ComponentArgument],
    ) -> Result<ComponentPayload, String> {
        (self.recorder)(arguments)
    }
}

impl fmt::Debug for MethodDescriptor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MethodDescriptor")
            .field("name", &self.name)
            .field("arguments", &self.arguments)
            .field("documentation", &self.documentation)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecordedComponentMethod {
    name: &'static str,
    payload: ComponentPayload,
}

impl RecordedComponentMethod {
    pub(crate) fn new(name: &'static str, payload: ComponentPayload) -> Self {
        Self { name, payload }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn payload(&self) -> &ComponentPayload {
        &self.payload
    }
}
