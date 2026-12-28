//! A private X11 helper hosts the selected browser or the WebKit view.
//! Both get the same clipped rectangle and teardown on EOF.

use gpui::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::process::{Command, Stdio};

pub(super) const DEPENDENCIES: &str =
    "Install Python 3 with PyGObject, python-xlib, GTK 3 and WebKitGTK 4.1. See Browser setup.";
pub(super) const FAILED: &str =
    "WebKit stopped. Check the GTK runtime, session bus and sandbox support, then try again.";

fn helper(runtime: &str, parent: u32, source: &str) -> Command {
    let mut cmd = Command::new(runtime);
    cmd.env_clear();
    // In particular, never inherit an inspector endpoint, sandbox overrides,
    // agent credentials or injected Python modules.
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
        .args(["-s", "-B", "-u", "-c", source])
        .arg(parent.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd
}

fn start(
    window: &Window,
    source: &str,
    configure: impl Fn(&mut Command),
) -> Result<std::process::Child, &'static str> {
    let xid = match HasWindowHandle::window_handle(window)
        .ok()
        .map(|h| h.as_raw())
    {
        Some(RawWindowHandle::Xcb(h)) => h.window.get(),
        Some(RawWindowHandle::Xlib(h)) => h.window as u32,
        _ => return Err("Browser needs X11. Start Herdr under X11 or XWayland."),
    };
    let spawn = |runtime| {
        let mut cmd = helper(runtime, xid, source);
        configure(&mut cmd);
        cmd.spawn()
    };
    match spawn("herdr-webkit-python") {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => spawn("python3"),
        result => result,
    }
    .map_err(|_| DEPENDENCIES)
}

pub(super) fn panel(window: &Window) -> Result<std::process::Child, &'static str> {
    start(window, include_str!("panel.py"), |cmd| {
        // Respect the same configuration roots used to enumerate profiles.
        for key in ["CHROME_USER_DATA_DIR", "CHROME_CONFIG_HOME"] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        cmd.env("MOZ_ENABLE_WAYLAND", "0");
    })
}

pub(super) fn spawn(
    window: &Window,
    home: &std::path::Path,
    external: &str,
) -> Result<std::process::Child, &'static str> {
    start(window, include_str!("linux.py"), |cmd| {
        cmd.arg(home).arg(external);
    })
}
