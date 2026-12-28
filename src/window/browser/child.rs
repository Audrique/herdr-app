//! Both child processes own their native event loop and keyboard input.
//! IPC carries placement, focus, fixed Linux actions and exit status. Only
//! a validated user navigation may supply an initial or routed URL.
//! EOF closes the view.

use super::Event;
#[cfg(target_os = "linux")]
use super::linux as platform;
use crate::window::AppWindow;
#[cfg(windows)]
use crate::window::browser::webview2 as platform;
use crate::workspace::settings;
use gpui::*;
use std::cell::RefCell;
use std::io::{BufReader, Read, Write};
use std::rc::Rc;
#[cfg(target_os = "linux")]
use std::sync::mpsc;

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
        // GTK is pinned to GDK_SCALE=1. The Windows toolbar follows its
        // parent monitor's DPI and needs the same minimum in logical units.
        let min_scale = if cfg!(windows) { scale.max(1.) } else { 1. };
        (width >= (200. * min_scale).ceil() as i32 && height >= (160. * min_scale).ceil() as i32)
            .then_some(Self(x, y, width, height))
    }
}

#[derive(Clone)]
pub(super) struct Host {
    tx: async_channel::Sender<String>,
    #[cfg(target_os = "linux")]
    pub(super) tabbed: bool,
    #[cfg(target_os = "linux")]
    finished: Rc<mpsc::Receiver<()>>,
    last: Rc<RefCell<Option<Rect>>>,
}

impl Host {
    pub(super) fn new(
        home: &std::path::Path,
        external: &str,
        events: async_channel::Sender<Event>,
        window: &mut Window,
        _: &mut Context<AppWindow>,
    ) -> Result<Self, &'static str> {
        #[cfg(target_os = "linux")]
        let child = platform::spawn(window, home, external)?;
        #[cfg(windows)]
        let child = {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let Some(RawWindowHandle::Win32(handle)) = HasWindowHandle::window_handle(window)
                .ok()
                .map(|h| h.as_raw())
            else {
                return Err("The browser requires a Windows desktop window.");
            };
            platform::spawn(handle.hwnd.get(), home, external)?
        };
        Ok(Self::from_child(child, events))
    }

    #[cfg(target_os = "linux")]
    pub(super) fn attach(
        launch: &crate::workspace::browser::Launch,
        events: async_channel::Sender<Event>,
        window: &Window,
    ) -> Result<Self, &'static str> {
        let config = serde_json::to_string(launch).map_err(|_| "Invalid browser path.")?;
        let mut host = Self::from_child(platform::panel(window)?, events);
        host.tabbed = true;
        let _ = host.tx.try_send(format!("{config}\n"));
        Ok(host)
    }

    fn from_child(mut child: std::process::Child, events: async_channel::Sender<Event>) -> Self {
        let mut input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        // Keep a stalled browser off the render thread.
        let (tx, rx) = async_channel::unbounded::<String>();
        #[cfg(target_os = "linux")]
        let (done, finished) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(message) = rx.recv_blocking() {
                if input.write_all(message.as_bytes()).is_err() {
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            for byte in BufReader::new(output).bytes().map_while(Result::ok) {
                let event = match byte {
                    b'+' => Event::Focus(true),
                    b'-' => Event::Focus(false),
                    b'~' => Event::Release,
                    #[cfg(target_os = "linux")]
                    b'!' => Event::LinkFailed,
                    _ => continue,
                };
                if events.try_send(event).is_err() {
                    break;
                }
            }
            let event = match child.wait().ok().and_then(|status| status.code()) {
                Some(0) => Event::Close,
                Some(2) => Event::Failed(platform::DEPENDENCIES),
                Some(3) => Event::Failed("The dedicated browser profile is busy or unavailable."),
                #[cfg(target_os = "linux")]
                Some(4) => Event::Failed("WebKit sandbox unavailable. Keep sandboxing enabled."),
                #[cfg(target_os = "linux")]
                Some(5) => Event::Failed(
                    "Cannot embed this browser. Check that it runs on the same X11 display or choose another profile.",
                ),
                #[cfg(target_os = "linux")]
                Some(6) => Event::Failed(
                    "Install python-xlib for the X11 browser panel. See Browser setup.",
                ),
                _ => Event::Failed(platform::FAILED),
            };
            #[cfg(target_os = "linux")]
            let _ = done.send(());
            let _ = events.try_send(event);
        });
        Self {
            tx,
            #[cfg(target_os = "linux")]
            tabbed: false,
            #[cfg(target_os = "linux")]
            finished: Rc::new(finished),
            last: Rc::default(),
        }
    }

    pub(super) fn close(&self) {
        // A canvas from the last rendered frame may still own a sender.
        self.tx.close();
    }

    #[cfg(target_os = "linux")]
    pub(super) fn wait_for_exit(&self, deadline: std::time::Instant) {
        let _ = self
            .finished
            .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()));
    }

    #[cfg(target_os = "linux")]
    pub(super) fn hide(&self) {
        if self.last.borrow().is_some() {
            self.blur();
            self.place(None);
        }
    }

    #[cfg(target_os = "linux")]
    pub(super) fn set_keys(&self, cx: &App) {
        if let Some(keys) = cx.try_global::<crate::keys::browser::BrowserKeys>() {
            let _ = self.tx.try_send(keys.message.clone());
        }
    }

    #[cfg(target_os = "linux")]
    pub(super) fn new_tab(&self) {
        let _ = self.tx.try_send("new\n".into());
    }

    #[cfg(target_os = "linux")]
    pub(super) fn navigate(&self, url: &str) {
        let _ = self.tx.try_send(format!("open {url}\n"));
    }

    pub(super) fn edit(&self, _: &mut Window, _: &mut Context<AppWindow>) {
        let _ = self.tx.try_send("edit\n".into());
    }

    pub(super) fn focus(&self, _: &mut Window, _: &mut Context<AppWindow>) {
        let _ = self.tx.try_send("focus\n".into());
    }

    pub(super) fn blur(&self) {
        let _ = self.tx.try_send("blur\n".into());
    }

    fn place(&self, rect: Option<Rect>) {
        if self.last.replace(rect) == rect {
            return;
        }
        let message = match rect {
            Some(Rect(x, y, w, h)) => format!("{x} {y} {w} {h}\n"),
            None => "hide\n".into(),
        };
        let _ = self.tx.try_send(message);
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
            .text_color(settings::color_or_literal("muted"))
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
    fn helper_receives_only_changed_geometry_and_focus_until_teardown() {
        let (tx, rx) = async_channel::unbounded();
        let host = super::Host {
            tx,
            #[cfg(target_os = "linux")]
            tabbed: true,
            #[cfg(target_os = "linux")]
            finished: std::rc::Rc::new(std::sync::mpsc::channel().1),
            last: Default::default(),
        };
        let rect = Some(Rect(8, 24, 360, 480));
        host.place(rect);
        host.place(rect);
        host.blur();
        host.place(None);
        host.place(None);
        let painter = host.clone();
        host.close();
        painter.blur();
        assert!(rx.is_closed());
        assert_eq!(
            std::iter::from_fn(|| rx.try_recv().ok()).collect::<Vec<_>>(),
            ["8 24 360 480\n", "blur\n", "hide\n"]
        );
    }

    #[test]
    fn clipped_surface_never_overlaps_the_parent_or_a_collapsed_panel() {
        let b = Bounds::new(point(px(10.2), px(19.2)), size(px(500.), px(300.)));
        let mask = Bounds::new(point(px(0.), px(30.)), size(px(400.3), px(260.)));
        assert_eq!(Rect::clipped(b, mask, 1.5), Some(Rect(16, 45, 584, 390)));
        assert_eq!(Rect::clipped(b, Bounds::default(), 1.), None);
        for (width, height) in [(199., 300.), (250., 159.)] {
            let small = Bounds::new(point(px(0.), px(0.)), size(px(width), px(height)));
            assert_eq!(Rect::clipped(small, small, 1.), None);
            if cfg!(windows) {
                assert_eq!(Rect::clipped(small, small, 2.), None);
            }
        }
    }
}
