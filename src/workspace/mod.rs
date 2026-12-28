//! Installed Desktop assets and their locations. User data lives outside the checkout.
#[cfg(target_os = "linux")]
pub(crate) mod browser;
pub(crate) mod programs;
pub(crate) mod settings;
pub(crate) mod text;
pub(crate) mod watch;

use crate::layout::Node;
use serde_json::Value;
use std::path::{Path, PathBuf};

mod install;
#[cfg(test)]
pub(crate) use install::write_mod_files;
pub use install::{clone_mod, install, install_layouts};

include!(concat!(env!("OUT_DIR"), "/default_mods.rs"));
include!(concat!(env!("OUT_DIR"), "/default_addons.rs"));
include!(concat!(env!("OUT_DIR"), "/frame_mods.rs"));

pub const DECLARATIONS: &str = include_str!("../../api/herdr.d.ts");

pub const MAIN: &str = "main";
pub const MAIN_JSON: &str = include_str!("../../defaults/layouts/main.json");
pub const SHIPPED: [&str; 1] = [MAIN];

pub fn main_layout() -> Node {
    serde_json::from_str(MAIN_JSON).expect("valid main layout")
}

/// The frame's own mods (welcome, ...): the app's, not the person's. Written
/// from the binary on every start, so no edit or broken mod can break them.
/// Loaded as `frame-<name>`.
pub fn frame_dir() -> PathBuf {
    app_dir().join("frame")
}

pub fn os_home() -> PathBuf {
    // HOME, or the profile folder on Windows.
    std::env::home_dir().unwrap_or_else(|| "/".into())
}

pub fn home() -> PathBuf {
    crate::platform::wsl::home().unwrap_or_else(os_home)
}

/// The app's home: `$HERDR_APP_HOME` (tests, experiments), else
/// `$XDG_CONFIG_HOME/herdr-app`, else `~/.config/herdr-app`, on every OS.
pub fn app_dir() -> PathBuf {
    let env = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    env("HERDR_APP_HOME").unwrap_or_else(|| {
        env("XDG_CONFIG_HOME")
            .unwrap_or_else(|| os_home().join(".config"))
            .join("herdr-app")
    })
}

pub fn mods_dir() -> PathBuf {
    app_dir().join("mods")
}

// Changing the props serialization also changes the identity of a saved store.
pub fn mod_store_path(home: &Path, name: &str, props: &Value) -> PathBuf {
    let file = if props.is_null() {
        "store.json".to_owned()
    } else {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        props.to_string().hash(&mut h);
        format!("store-{:016x}.json", h.finish())
    };
    home.join("data").join(name).join(file)
}
