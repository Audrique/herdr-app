//! GTK owns its own event loop, display connection, X child and browser UI.
//! The app sends layout, focus and shortcuts for a fixed set of browser
//! actions. EOF tears the child down even if destructors did not run.

use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::process::{Command, Stdio};

pub(super) const DEPENDENCIES: &str =
    "Install Python 3 with PyGObject, python-xlib, GTK 3 and WebKitGTK 4.1. See Browser setup.";
pub(super) const FAILED: &str =
    "WebKit stopped. Check the GTK runtime, session bus and sandbox support, then try again.";

fn helper(runtime: &str, parent: u32, home: &std::path::Path, external: &str) -> Command {
    let mut cmd = Command::new(runtime);
    cmd.env_clear();
    // In particular, never inherit an inspector endpoint, sandbox overrides,
    // agent credentials, injected Python modules or a Chromium profile.
    for key in [
        "PATH",
        "HOME",
        "DISPLAY",
        "XAUTHORITY",
        "XDG_RUNTIME_DIR",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_DIRS",
        "XDG_CURRENT_DESKTOP",
        "DBUS_SESSION_BUS_ADDRESS",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "SSL_CERT_FILE",
        "NIX_SSL_CERT_FILE",
        "GI_TYPELIB_PATH",
        "LD_LIBRARY_PATH",
        "GIO_EXTRA_MODULES",
        "GTK_PATH",
        "FONTCONFIG_FILE",
        "FONTCONFIG_PATH",
    ] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    cmd.current_dir("/")
        .env("GDK_BACKEND", "x11")
        .env("GDK_SCALE", "1")
        // A Nix python.withPackages wrapper supplies its own module path.
        // No inherited PYTHONPATH, user site or writable working directory.
        .args(["-s", "-B", "-u", "-c", include_str!("linux.py")])
        .arg(parent.to_string())
        .arg(home)
        .arg(external)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd
}

pub(super) fn spawn(
    window: &Window,
    home: &std::path::Path,
    external: &str,
) -> Result<std::process::Child, &'static str> {
    let xid = match HasWindowHandle::window_handle(window)
        .ok()
        .map(|h| h.as_raw())
    {
        Some(RawWindowHandle::Xcb(h)) => h.window.get(),
        Some(RawWindowHandle::Xlib(h)) => h.window as u32,
        _ => {
            return Err("Persistent browsing requires X11. Start Herdr under X11 or XWayland.");
        }
    };
    match helper("herdr-webkit-python", xid, home, external).spawn() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            helper("python3", xid, home, external).spawn()
        }
        result => result,
    }
    .map_err(|_| DEPENDENCIES)
}
