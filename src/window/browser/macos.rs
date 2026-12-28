//! AppKit and WKWebView own the page, address field and toolbar. GPUI lays out
//! the whole native view and receives only focus, yield and close signals.

use super::Event;
use crate::window::AppWindow;
use crate::workspace::settings;
use gpui::*;
use std::ffi::{CString, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::ptr::NonNull;

unsafe extern "C" {
    fn herdr_browser_create(
        home: *const c_char,
        external: *const c_char,
        token: *const c_void,
        notify: extern "C" fn(*const c_void, u8),
    ) -> *mut c_void;
    fn herdr_browser_edit(view: *mut c_void);
    fn herdr_browser_release(view: *mut c_void);
}

type Sender = async_channel::Sender<Event>;

extern "C" fn notify(token: *const c_void, close: u8) {
    // SAFETY: Host owns this allocation until herdr_browser_release clears
    // the callback. AppKit invokes it synchronously on the main thread.
    let events = unsafe { &*token.cast::<Sender>() };
    let _ = events.try_send(if close == 0 {
        Event::Release
    } else {
        Event::Close
    });
}

pub(super) struct Host {
    native: NonNull<c_void>,
    view: NativeView,
    _token: Box<Sender>,
    _subscriptions: [Subscription; 2],
}

impl Drop for Host {
    fn drop(&mut self) {
        // SAFETY: Each successful create transfers exactly one retain to
        // this Host. GPUI owns a separate retain until its last draw drops.
        unsafe { herdr_browser_release(self.native.as_ptr()) };
    }
}

impl Host {
    pub(super) fn new(
        home: &std::path::Path,
        external: &str,
        events: Sender,
        window: &mut Window,
        cx: &mut Context<AppWindow>,
    ) -> Result<Self, &'static str> {
        let home = CString::new(home.as_os_str().as_bytes()).map_err(|_| "Invalid app home.")?;
        let external = CString::new(external).map_err(|_| "Invalid browser selection.")?;
        let token = Box::new(events.clone());
        // SAFETY: Valid nul-terminated inputs are copied by the native
        // constructor. The callback token stays boxed for the view lifetime.
        let native = NonNull::new(unsafe {
            herdr_browser_create(
                home.as_ptr(),
                external.as_ptr(),
                std::ptr::from_ref(&*token).cast(),
                notify,
            )
        })
        .ok_or("Persistent browsing needs macOS 14 or newer for a separate WebKit profile.")?;
        // SAFETY: The constructor returns a retained, unattached NSView.
        let view = unsafe { NativeView::new(native, window, cx) }.map_err(|_| {
            // SAFETY: No Host took ownership on this path.
            unsafe { herdr_browser_release(native.as_ptr()) };
            "This window cannot host a native browser."
        })?;
        view.set_background(settings::color_or_literal("background"), cx);
        let focus = view.focus_handle(cx);
        let gained = events.clone();
        let subscriptions = [
            cx.on_focus(&focus, window, move |_, _, _| {
                let _ = gained.try_send(Event::Focus(true));
            }),
            cx.on_blur(&focus, window, move |_, _, _| {
                let _ = events.try_send(Event::Focus(false));
            }),
        ];
        focus.focus(window, cx);
        Ok(Self {
            native,
            view,
            _token: token,
            _subscriptions: subscriptions,
        })
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<AppWindow>) {
        self.view.focus_handle(cx).focus(window, cx);
    }

    pub(super) fn edit(&self, window: &mut Window, cx: &mut Context<AppWindow>) {
        self.focus(window, cx);
        // SAFETY: Host retains the native view and runs on the AppKit thread.
        unsafe { herdr_browser_edit(self.native.as_ptr()) };
    }

    pub(super) fn surface(&self, _: bool) -> AnyElement {
        // NativeView is composited below GPUI, including dialogs and masks.
        self.view.clone().into_any_element()
    }
}
