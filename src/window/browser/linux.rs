//! GTK owns its own event loop, display connection, X child and browser UI.
//! This pipe carries layout and focus only. EOF tears the child down even
//! when the app exits without running destructors.

use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::io::{BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;

const DEPENDENCIES: &str =
    "Install Python 3 with PyGObject, python-xlib, GTK 3 and WebKitGTK 4.1. See Browser setup.";
const FAILED: &str =
    "WebKit stopped. Check the GTK runtime, session bus and sandbox support, then try again.";

#[derive(Clone, Copy, PartialEq, Debug)]
struct Rect(i32, i32, i32, i32);

impl Rect {
    // Stay inside the visible panel, including at a fractional monitor scale.
    fn clipped(bounds: Bounds<Pixels>, mask: Bounds<Pixels>, scale: f32) -> Option<Self> {
        let b = bounds.intersect(&mask);
        let x = (f32::from(b.left()) * scale).ceil() as i32;
        let y = (f32::from(b.top()) * scale).ceil() as i32;
        let width = (f32::from(b.right()) * scale).floor() as i32 - x;
        let height = (f32::from(b.bottom()) * scale).floor() as i32 - y;
        (width >= 200 && height >= 160).then_some(Self(x, y, width, height))
    }
}

#[derive(Clone)]
pub(super) struct Host {
    tx: mpsc::Sender<String>,
    last: Rc<RefCell<Option<Rect>>>,
}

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

impl Host {
    pub(super) fn new(
        home: &std::path::Path,
        external: &str,
        events: async_channel::Sender<Event>,
        window: &mut Window,
        _: &mut Context<AppWindow>,
    ) -> Result<Self, &'static str> {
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
        let mut child = match helper("herdr-webkit-python", xid, home, external).spawn() {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                helper("python3", xid, home, external).spawn()
            }
            result => result,
        }
        .map_err(|_| DEPENDENCIES)?;
        let mut input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        // Keep a stalled browser off the render thread.
        let (tx, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            for message in rx {
                if input.write_all(message.as_bytes()).is_err() {
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            for byte in BufReader::new(output).bytes().map_while(Result::ok) {
                let focus = match byte {
                    b'+' => true,
                    b'-' => false,
                    _ => continue,
                };
                if events.try_send(Event::Focus(focus)).is_err() {
                    break;
                }
            }
            let event = match child.wait().ok().and_then(|status| status.code()) {
                Some(0) => Event::Close,
                Some(2) => Event::Failed(DEPENDENCIES),
                Some(3) => Event::Failed("The dedicated browser profile is busy or unavailable."),
                Some(4) => Event::Failed("WebKit sandbox unavailable. Keep sandboxing enabled."),
                _ => Event::Failed(FAILED),
            };
            let _ = events.try_send(event);
        });
        Ok(Self {
            tx,
            last: Rc::default(),
        })
    }

    pub(super) fn focus(&self, _: &mut Window, _: &mut Context<AppWindow>) {
        let _ = self.tx.send("focus\n".into());
    }

    pub(super) fn blur(&self) {
        let _ = self.tx.send("blur\n".into());
    }

    fn place(&self, rect: Option<Rect>) {
        if self.last.replace(rect) == rect {
            return;
        }
        let message = match rect {
            Some(Rect(x, y, w, h)) => format!("{x} {y} {w} {h}\n"),
            None => "hide\n".into(),
        };
        let _ = self.tx.send(message);
    }

    pub(super) fn surface(&self, covered: bool) -> AnyElement {
        let host = self.clone();
        let placeholder = if covered {
            "Browser hidden while a dialog is open"
        } else if self.last.borrow().is_none() {
            "Enlarge the panel if the browser doesn’t appear"
        } else {
            "Page hidden from Herdr snapshots"
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(settings::z(12.))
            .text_color(c("muted"))
            .child(placeholder)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let rect = if covered {
                            None
                        } else {
                            Rect::clipped(
                                bounds,
                                window.content_mask().bounds,
                                window.scale_factor(),
                            )
                        };
                        host.place(rect);
                    },
                )
                .absolute()
                .size_full(),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::Rect;
    use gpui::{Bounds, point, px, size};
    #[test]
    fn clipped_surface_never_overlaps_the_parent_or_a_collapsed_panel() {
        let b = Bounds::new(point(px(10.2), px(19.2)), size(px(500.), px(300.)));
        let mask = Bounds::new(point(px(0.), px(30.)), size(px(400.3), px(260.)));
        assert_eq!(Rect::clipped(b, mask, 1.5), Some(Rect(16, 45, 584, 390)));
        assert_eq!(Rect::clipped(b, Bounds::default(), 1.), None);
        for (width, height) in [(199., 300.), (250., 159.)] {
            let small = Bounds::new(point(px(0.), px(0.)), size(px(width), px(height)));
            assert_eq!(Rect::clipped(small, small, 1.), None);
        }
    }
}
