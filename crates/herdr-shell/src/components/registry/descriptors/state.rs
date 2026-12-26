use super::super::RetainedStateStore;
use super::arguments::{ArgumentDescriptor, ComponentArgument, ComponentDataValue};
use gpui::{App, Window};
use std::any::Any;
use std::fmt;
use std::sync::Arc;

/// A retained, adapter-owned value created on GPUI's application thread.
///
/// Unlike [`ComponentPayload`], the value intentionally need not be `Send` or
/// `Sync`: GPUI entities and component state are owned by the app thread.
pub type RetainedState = Box<dyn Any + 'static>;

type StateFactory = dyn Fn(&[ComponentArgument], &mut Window, &mut App) -> Result<RetainedState, String>
    + Send
    + Sync
    + 'static;

type PreparedStateCall =
    Box<dyn FnOnce(&mut Window, &mut App) -> anyhow::Result<ComponentDataValue>>;

type PrepareStateCall = dyn Fn(
        &RetainedStateStore,
        u64,
        &'static str,
        Vec<ComponentDataValue>,
    ) -> anyhow::Result<PreparedStateCall>
    + Send
    + Sync;

/// An opt-in operation on retained state. Clone the handle before entering GPUI,
/// so callbacks never execute with the registry's state table borrowed.
#[derive(Clone)]
pub struct StateMethodDescriptor {
    name: &'static str,
    signature: &'static str,
    readonly: bool,
    prepare: Arc<PrepareStateCall>,
}

impl StateMethodDescriptor {
    pub fn new<T: Any + Clone>(
        name: &'static str,
        signature: &'static str,
        call: impl Fn(
            &T,
            &[ComponentDataValue],
            &mut Window,
            &mut App,
        ) -> anyhow::Result<ComponentDataValue>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        let call = Arc::new(call);
        Self {
            name,
            signature,
            readonly: false,
            prepare: Arc::new(move |store, handle, kind, args| {
                let state = store.with::<T, _>(handle, kind, Clone::clone)?;
                let call = call.clone();
                Ok(Box::new(move |window, cx| call(&state, &args, window, cx)))
            }),
        }
    }
    pub fn with_readonly(mut self, readonly: bool) -> Self {
        self.readonly = readonly;
        self
    }
    pub fn name(&self) -> &'static str {
        self.name
    }
    /// TypeScript parameter list and result, e.g. `(): string`.
    pub fn signature(&self) -> &'static str {
        self.signature
    }
    pub fn is_readonly(&self) -> bool {
        self.readonly
    }
    pub(crate) fn prepare(
        &self,
        store: &RetainedStateStore,
        handle: u64,
        kind: &'static str,
        args: Vec<ComponentDataValue>,
    ) -> anyhow::Result<PreparedStateCall> {
        (self.prepare)(store, handle, kind, args)
    }
}

#[derive(Clone)]
pub struct StateDescriptor {
    methods: Vec<StateMethodDescriptor>,
    export: &'static str,
    kind: &'static str,
    arguments: Vec<ArgumentDescriptor>,
    documentation: Option<&'static str>,
    factory: Arc<StateFactory>,
}

impl StateDescriptor {
    /// Registers an app-thread state factory.
    ///
    /// The shell validates arguments first, and only publishes the returned
    /// value after the factory succeeds. On error it rolls back callbacks
    /// recorded while validating arguments and inserts no retained-state slot.
    /// The factory itself is responsible for transactional behavior: it must
    /// not perform irreversible external side effects before returning `Ok`.
    pub fn new(
        export: &'static str,
        kind: &'static str,
        arguments: Vec<ArgumentDescriptor>,
        factory: impl Fn(&[ComponentArgument], &mut Window, &mut App) -> Result<RetainedState, String>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            methods: Vec::new(),
            export,
            kind,
            arguments,
            documentation: None,
            factory: Arc::new(factory),
        }
    }

    pub fn with_documentation(mut self, documentation: &'static str) -> Self {
        self.documentation = Some(documentation);
        self
    }

    pub fn with_methods(mut self, methods: Vec<StateMethodDescriptor>) -> Self {
        self.methods = methods;
        self
    }
    pub fn methods(&self) -> &[StateMethodDescriptor] {
        &self.methods
    }

    pub fn export(&self) -> &'static str {
        self.export
    }

    pub fn kind(&self) -> &'static str {
        self.kind
    }

    pub fn arguments(&self) -> &[ArgumentDescriptor] {
        &self.arguments
    }

    pub fn documentation(&self) -> Option<&'static str> {
        self.documentation
    }

    pub(crate) fn create(
        &self,
        arguments: &[ComponentArgument],
        window: &mut Window,
        cx: &mut App,
    ) -> Result<RetainedState, String> {
        (self.factory)(arguments, window, cx)
    }
}

impl fmt::Debug for StateDescriptor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StateDescriptor")
            .field("export", &self.export)
            .field("kind", &self.kind)
            .field("arguments", &self.arguments)
            .field("documentation", &self.documentation)
            .finish_non_exhaustive()
    }
}
