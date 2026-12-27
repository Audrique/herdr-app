//! Desktop services whose implementations depend on the operating system.
pub(crate) mod badge;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) mod macos;
pub(crate) mod notifications;
pub(crate) mod process_cwd;
pub(crate) mod sound;
pub(crate) mod spawn;
pub(crate) mod wsl;
