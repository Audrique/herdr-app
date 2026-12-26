use std::fmt;

#[derive(Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum RegistryError {
    IncompatibleApiVersion {
        expected: u32,
        actual: u32,
    },
    DuplicateComponent(&'static str),
    InvalidComponent(&'static str),
    DuplicateExport(&'static str),
    InvalidExport(&'static str),
    InvalidMethod {
        component: &'static str,
        method: &'static str,
    },
    InvalidArgument {
        component: &'static str,
        callable: &'static str,
        argument: &'static str,
    },
    DuplicateArgument {
        component: &'static str,
        callable: &'static str,
        argument: &'static str,
    },
    InvalidArgumentSchema {
        component: &'static str,
        callable: &'static str,
        argument: &'static str,
        reason: &'static str,
    },
    RequiredArgumentAfterOptional {
        component: &'static str,
        callable: &'static str,
        argument: &'static str,
    },
    DuplicateMethod {
        component: &'static str,
        method: &'static str,
    },
    UndocumentedMethod {
        component: &'static str,
        method: &'static str,
    },
    UnreachableMethodVocabulary {
        component: &'static str,
        method: &'static str,
        literal: &'static str,
    },
    InvalidDeprecationReplacement {
        component: &'static str,
        export: &'static str,
        replacement: &'static str,
    },
    EmptyConstructorList(&'static str),
    InvalidStateKind(&'static str),
    DuplicateStateKind(&'static str),
    InvalidModuleSpecifier(&'static str),
}

impl fmt::Display for RegistryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IncompatibleApiVersion { expected, actual } => write!(
                formatter,
                "component registry API version {actual} is incompatible; expected {expected}"
            ),
            Self::DuplicateComponent(name) => {
                write!(formatter, "component `{name}` is already registered")
            }
            Self::InvalidComponent(name) => write!(
                formatter,
                "component name `{name}` is not a valid non-reserved identifier"
            ),
            Self::DuplicateExport(name) => {
                write!(
                    formatter,
                    "JavaScript export `{name}` is already registered"
                )
            }
            Self::InvalidExport(name) => write!(
                formatter,
                "JavaScript export `{name}` is not a valid non-reserved identifier"
            ),
            Self::InvalidMethod { component, method } => write!(
                formatter,
                "component `{component}` method `{method}` is not a valid non-reserved identifier"
            ),
            Self::InvalidArgument {
                component,
                callable,
                argument,
            } => write!(
                formatter,
                "component `{component}` callable `{callable}` argument `{argument}` is not a valid non-reserved identifier"
            ),
            Self::DuplicateArgument {
                component,
                callable,
                argument,
            } => write!(
                formatter,
                "component `{component}` callable `{callable}` repeats argument `{argument}`"
            ),
            Self::InvalidArgumentSchema {
                component,
                callable,
                argument,
                reason,
            } => write!(
                formatter,
                "component `{component}` callable `{callable}` argument `{argument}` has an invalid schema: {reason}"
            ),
            Self::RequiredArgumentAfterOptional {
                component,
                callable,
                argument,
            } => write!(
                formatter,
                "component `{component}` callable `{callable}` has required argument `{argument}` after an optional argument"
            ),
            Self::UndocumentedMethod { component, method } => write!(
                formatter,
                "component `{component}` method `{method}` has no documentation; \
                 call MethodDescriptor::with_documentation"
            ),
            Self::UnreachableMethodVocabulary {
                component,
                method,
                literal,
            } => write!(
                formatter,
                "component `{component}` method `{method}` declares `{literal}`, which the \
                 runtime's own `{method}` check rejects before the call can reach the \
                 component; the method would be unreachable by any value, so either match \
                 that vocabulary or choose another method name"
            ),
            Self::DuplicateMethod { component, method } => {
                write!(
                    formatter,
                    "component `{component}` registers method `{method}` twice"
                )
            }
            Self::InvalidDeprecationReplacement {
                component,
                export,
                replacement,
            } => write!(
                formatter,
                "component `{component}` deprecated export `{export}` must name another export from the same descriptor, not `{replacement}`"
            ),
            Self::EmptyConstructorList(name) => {
                write!(
                    formatter,
                    "component `{name}` has no JavaScript constructor"
                )
            }
            Self::InvalidStateKind(kind) => {
                write!(
                    formatter,
                    "state kind `{kind}` is not a valid non-reserved identifier"
                )
            }
            Self::DuplicateStateKind(kind) => {
                write!(formatter, "state kind `{kind}` is already registered")
            }
            Self::InvalidModuleSpecifier(specifier) => write!(
                formatter,
                "`{specifier}` is not a usable component module specifier; it must be non-empty \
                 and must not be one of the runtime's own modules"
            ),
        }
    }
}

impl std::error::Error for RegistryError {}
