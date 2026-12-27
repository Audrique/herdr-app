//! Application identity, resources, dependencies and reloads.
pub(crate) mod assets;
pub(crate) mod dependencies;
pub(crate) mod identity;
pub mod manifest;
pub(crate) mod mount;
mod source;
pub use source::ApplicationSource;
pub(crate) mod watch;
