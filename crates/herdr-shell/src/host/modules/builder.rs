use super::{HostArguments, HostError, HostResult, HostValue, validation};
use crate::components::ComponentFactory;
use std::{collections::BTreeMap, future::Future, pin::Pin, rc::Rc};

pub type HostFuture = Pin<Box<dyn Future<Output = HostResult> + Send>>;
type Function = Rc<dyn Fn(&HostArguments) -> HostResult>;
type Start = Rc<dyn Fn(&HostArguments) -> Result<HostFuture, HostError>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ExportKind {
    Function,
    Async,
    Component,
}

#[derive(Clone)]
pub(super) enum Export {
    Function(Function),
    Async {
        start: Start,
        cancelled: Option<HostValue>,
    },
    Component(ComponentFactory),
}

impl Export {
    fn kind(&self) -> ExportKind {
        match self {
            Self::Function(_) => ExportKind::Function,
            Self::Async { .. } => ExportKind::Async,
            Self::Component(_) => ExportKind::Component,
        }
    }
}

/// Configure one bare import. Registering a name again replaces its entire export.
/// `Policy::with_host_module` checks the final names and declarations.
#[derive(Clone)]
#[must_use]
pub struct HostModule {
    name: String,
    exports: BTreeMap<String, Export>,
    declarations: Option<String>,
}

impl HostModule {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            exports: BTreeMap::new(),
            declarations: None,
        }
    }

    fn export(mut self, name: impl Into<String>, export: Export) -> Self {
        self.exports.insert(name.into(), export);
        self
    }

    /// The constructor runs on the window thread when the component is displayed.
    pub fn component(
        self,
        name: impl Into<String>,
        build: impl for<'a> Fn(
            crate::ComponentArgs<'a>,
            &mut gpui::Window,
            &mut gpui::App,
        ) -> gpui::AnyElement
        + 'static,
    ) -> Self {
        self.export(name, Export::Component(ComponentFactory::new(build)))
    }

    /// A synchronous function runs in the script's call scope. Avoid re-entering the VM.
    pub fn function(
        self,
        name: impl Into<String>,
        body: impl Fn(&HostArguments) -> HostResult + 'static,
    ) -> Self {
        self.export(name, Export::Function(Rc::new(body)))
    }

    /// Validate arguments and copy app state in `body` on the main thread.
    /// Its future runs in the background. Closing the owner leaves the promise pending.
    pub fn async_function<F>(
        self,
        name: impl Into<String>,
        body: impl Fn(&HostArguments) -> Result<F, HostError> + 'static,
    ) -> Self
    where
        F: Future<Output = HostResult> + Send + 'static,
    {
        self.task(name, None, body)
    }

    /// Calling `cancel()` drops the future and resolves the promise with `cancelled`.
    pub fn cancellable_async_function<F>(
        self,
        name: impl Into<String>,
        cancelled: HostValue,
        body: impl Fn(&HostArguments) -> Result<F, HostError> + 'static,
    ) -> Self
    where
        F: Future<Output = HostResult> + Send + 'static,
    {
        self.task(name, Some(cancelled), body)
    }

    fn task<F>(
        self,
        name: impl Into<String>,
        cancelled: Option<HostValue>,
        body: impl Fn(&HostArguments) -> Result<F, HostError> + 'static,
    ) -> Self
    where
        F: Future<Output = HostResult> + Send + 'static,
    {
        let start = Rc::new(move |args: &HostArguments| Ok(Box::pin(body(args)?) as HostFuture));
        self.export(name, Export::Async { start, cancelled })
    }

    /// Supply the body of the TypeScript module. Registration checks export
    /// names. Without a declaration the editor uses HostValue signatures.
    pub fn declarations(mut self, typescript: impl Into<String>) -> Self {
        self.declarations = Some(typescript.into());
        self
    }

    pub(super) fn finish(self) -> Result<RegisteredModule, HostError> {
        validation::check(
            &self.name,
            self.exports.keys().map(String::as_str),
            self.declarations.as_deref(),
        )?;
        let key = surface_key(&self.exports);
        Ok(RegisteredModule { module: self, key })
    }
}

// Construction ends at registration. Both the import cache and the editor
// read the exact kinds validated here, even when a name was rebound.
#[derive(Clone)]
pub(crate) struct RegisteredModule {
    module: HostModule,
    key: String,
}

impl RegisteredModule {
    pub(crate) fn name(&self) -> &str {
        &self.module.name
    }
    pub(crate) fn surface_key(&self) -> &str {
        &self.key
    }
    pub(crate) fn declared(&self) -> Option<&str> {
        self.module.declarations.as_deref()
    }
    pub(crate) fn exports(&self) -> impl Iterator<Item = (&str, ExportKind)> {
        self.module
            .exports
            .iter()
            .map(|(name, export)| (name.as_str(), export.kind()))
    }

    pub(super) fn export(&self, name: &str) -> Option<&Export> {
        self.module.exports.get(name)
    }

    pub(crate) fn resolve_component(&self, name: &str) -> Result<ComponentFactory, HostError> {
        match self.module.exports.get(name) {
            Some(Export::Component(factory)) => Ok(factory.clone()),
            _ => Err(HostError::new(format!(
                "HostModule `{}` has no component `{name}`",
                self.name()
            ))),
        }
    }
}

fn surface_key(exports: &BTreeMap<String, Export>) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for (name, export) in exports {
        hash.update([export.kind() as u8]);
        hash.update(name.as_bytes());
        hash.update([0]);
    }
    format!("{:x}", hash.finalize())
}
