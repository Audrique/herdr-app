//! Scripts import only the modules registered on their mount policy.
//! Every call resolves the current export again so a revoked binding cannot
//! keep using an earlier factory. Async work owns its arguments across awaits.
//!
//! ```no_run
//! use herdr_shell::{HostModule, HostValue, Policy};
//!
//! let policy = Policy::new().with_host_module(
//!     HostModule::new("workspace")
//!         .function("project_name", |_| Ok(HostValue::from("Herdr"))),
//! )?;
//! # Ok::<(), herdr_shell::HostError>(())
//! ```

mod arguments;
mod builder;
mod registry;
#[cfg(test)]
mod tests;
mod validation;
mod value;

pub(crate) use arguments::safe_integer;
pub use arguments::{HostArguments, HostError, HostResult};
pub(crate) use builder::ExportKind;
pub use builder::{HostFuture, HostModule};
pub(crate) use registry::HostModules;
pub use value::{HostObject, HostValue};

/// Built-ins are resolved before any host or Git modules.
pub const RESERVED_SPECIFIERS: &[&str] = &[
    // The runtime's own modules.
    "gpui-kit",
    "gpui",
    "gpui-base",
    "gpui-component",
    "gpui-shell",
    "gpui-fps",
    // The Standard Runtime.
    "buffer",
    "console",
    "crypto",
    "fs/promises",
    "net",
    "os",
    "path",
    "process",
    "url",
    "websocket",
    "zlib",
];

fn list(names: &[&str]) -> String {
    if names.is_empty() {
        "nothing".to_owned()
    } else {
        names.join(", ")
    }
}
