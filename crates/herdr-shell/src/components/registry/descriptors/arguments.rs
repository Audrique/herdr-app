use std::any::Any;
use std::fmt;
use std::sync::Arc;

#[derive(Clone)]
pub struct ComponentPayload(Arc<dyn Any + Send + Sync>);

impl ComponentPayload {
    pub fn new<T: Any + Send + Sync>(value: T) -> Self {
        Self(Arc::new(value))
    }

    pub fn downcast_ref<T: Any>(&self) -> Option<&T> {
        self.0.downcast_ref()
    }
}

impl fmt::Debug for ComponentPayload {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("ComponentPayload").finish()
    }
}

impl PartialEq for ComponentPayload {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum ComponentArgument {
    String(String),
    Number(f64),
    Boolean(bool),
    Element(u32),
    Entity { kind: &'static str, handle: u64 },
    Callback(u64),
    Enum(String),
    Array(Vec<ComponentArgument>),
    Optional(Option<Box<ComponentArgument>>),
}

/// A value an adapter may pass back to a JavaScript component callback.
///
/// This intentionally stays closed: opaque shell handles and retained element
/// descriptions never cross back into the script event boundary.
#[derive(Clone, Debug, PartialEq)]
pub enum ComponentCallbackArgument {
    String(String),
    Number(f64),
    Boolean(bool),
    /// A list, for a component that reports a set rather than a single value —
    /// an accordion says which sections are open, not which one was clicked.
    Array(Vec<ComponentCallbackArgument>),
}

/// A deliberately closed value returned by a script-backed component delegate.
#[derive(Clone, Debug, PartialEq)]
pub enum ComponentCallbackValue {
    Null,
    String(String),
    Number(f64),
    Boolean(bool),
}

/// Immutable plain data returned by a generation-bound delegate snapshot.
#[derive(Clone, Debug, PartialEq)]
pub enum ComponentDataValue {
    Null,
    Boolean(bool),
    Number(f64),
    String(String),
    Array(Vec<ComponentDataValue>),
    Object(Vec<(String, ComponentDataValue)>),
}

#[derive(Clone, Debug)]
pub struct ComponentDelegateSnapshot {
    rows: Arc<[ComponentDataValue]>,
}

impl ComponentDelegateSnapshot {
    pub fn new(rows: Vec<ComponentDataValue>) -> Self {
        Self { rows: rows.into() }
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    pub fn row(&self, index: usize) -> anyhow::Result<&ComponentDataValue> {
        self.rows.get(index).ok_or_else(|| {
            anyhow::anyhow!(
                "delegate row index {index} is out of bounds for {} rows",
                self.rows.len()
            )
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ArgumentSchema {
    String,
    Number,
    Boolean,
    Element,
    Entity(&'static str),
    Callback(&'static str),
    Enum(&'static [&'static str]),
    Array(Box<ArgumentSchema>),
    Optional(Box<ArgumentSchema>),
}

/// One argument of a registered constructor, method, or state factory.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArgumentDescriptor {
    name: &'static str,
    schema: ArgumentSchema,
}

impl ArgumentDescriptor {
    pub const fn new(name: &'static str, schema: ArgumentSchema) -> Self {
        Self { name, schema }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn schema(&self) -> &ArgumentSchema {
        &self.schema
    }
}
