//! Herdr's GPUI host for QuickJS views. Scripts produce descriptions and native
//! components replay snapshots. The style surface uses the inspector reflection
//! table, so gpui-base's inspector feature is enabled throughout the build.

mod application;
mod components;
mod host;
#[cfg(test)]
mod init_tests;
mod materialize;
mod quickjs;
mod runtime;
#[cfg(test)]
mod tests;
mod typings;
pub mod view;

#[cfg(feature = "render-test-support")]
pub use application::mount::DescriptionSession;
pub use application::watch::application_file_counts;
pub use application::{ApplicationSource, manifest};
#[cfg(test)]
use host::capability::install as set_capabilities;
pub use host::modules as host_modules;
#[cfg(test)]
use host::modules::{clear_exported_modules, export_module};
pub use host::policy::Policy;
#[cfg(test)]
use quickjs::bindings::host::set_storage_path;
pub use runtime::metrics;
pub use runtime::{app_data_dir, path_identity as bundle_id_for_path};
pub use typings::{type_declarations, write_type_declarations};
pub use view::drag_paths::DraggedPaths;
pub use view::{action, dock, root, snapshot};

pub use anyhow;
pub use application::assets::AppAssets;
pub use application::watch::Watcher;
pub use components::ComponentArgs;
pub use gpui;
pub use host::capability::{Capabilities, ExecuteGrant, HttpRequestGrant, NetworkGrant};
pub use host::modules::{
    HostArguments, HostError, HostModule, HostObject, HostResult, HostValue, RESERVED_SPECIFIERS,
};
pub use host::process::capture_host_output;
pub use quickjs::ShellRuntime;
pub use runtime::error::ShellError;
pub use runtime::metrics::RuntimeMetrics;
pub use runtime::scope::{ScopePhase, with_current, with_current_app};
pub use runtime::value::set_pixel_scale;
pub use runtime::{ExitHandler, ExitRequest, clear_exit_handler, failure_surface, on_exit_request};
pub use view::ScriptView;
pub use view::root::{DialogOptions, ShellRoot, ToastLevel, ToastRequest};
pub use view::snapshot::RenderSnapshot;

use gpui::App;

/// Install GPUI defaults and the script styling table at startup.
pub fn init(cx: &mut App) {
    gpui_base::init(cx);
    // Keep controls and arrow keys consistent across locales. Paragraphs choose their own direction.
    gpui_base::LayoutDirection::Ltr.set_global(cx);
    materialize::style::init();
}
