mod arguments;
mod methods;
mod state;

pub use arguments::{
    ArgumentDescriptor, ArgumentSchema, ComponentArgument, ComponentCallbackArgument,
    ComponentCallbackValue, ComponentDataValue, ComponentDelegateSnapshot, ComponentPayload,
};
pub use methods::{ConstructorDescriptor, MethodDescriptor, RecordedComponentMethod};
pub use state::{RetainedState, StateDescriptor, StateMethodDescriptor};

use super::MaterializeRequest;
use gpui::AnyElement;
use std::fmt;
use std::sync::Arc;

pub trait ComponentMaterializer: Send + Sync + 'static {
    fn materialize(&self, request: MaterializeRequest<'_>) -> anyhow::Result<AnyElement>;
}

/// One registered component: what a script can construct, what it can call on
/// the result, and who turns the recording into an element.
///
/// Built rather than written as a literal, so that a later field is an added
/// `with_` method instead of a break in every adapter that registers anything.
pub struct ComponentDescriptor {
    name: &'static str,
    constructors: Vec<ConstructorDescriptor>,
    methods: Vec<MethodDescriptor>,
    documentation: Option<&'static str>,
    materializer: Arc<dyn ComponentMaterializer>,
}

impl ComponentDescriptor {
    pub fn new(name: &'static str, materializer: Arc<dyn ComponentMaterializer>) -> Self {
        Self {
            name,
            constructors: Vec::new(),
            methods: Vec::new(),
            documentation: None,
            materializer,
        }
    }

    pub fn with_constructors(mut self, constructors: Vec<ConstructorDescriptor>) -> Self {
        self.constructors = constructors;
        self
    }

    pub fn with_methods(mut self, methods: Vec<MethodDescriptor>) -> Self {
        self.methods = methods;
        self
    }

    /// The doc comment carried into `gpui-kit.d.ts` for this component's element
    /// interface and every one of its constructor exports.
    pub fn with_documentation(mut self, documentation: &'static str) -> Self {
        self.documentation = Some(documentation);
        self
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn constructors(&self) -> &[ConstructorDescriptor] {
        &self.constructors
    }

    pub fn methods(&self) -> &[MethodDescriptor] {
        &self.methods
    }

    pub fn documentation(&self) -> Option<&'static str> {
        self.documentation
    }

    pub(crate) fn materializer(&self) -> &Arc<dyn ComponentMaterializer> {
        &self.materializer
    }
}

impl fmt::Debug for ComponentDescriptor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ComponentDescriptor")
            .field("name", &self.name)
            .field("constructors", &self.constructors)
            .field("methods", &self.methods)
            .field("documentation", &self.documentation)
            .finish_non_exhaustive()
    }
}
