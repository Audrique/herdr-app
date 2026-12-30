use super::{WindowHost, shared_store};
use serde_json::Value;
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    sync::mpsc::Sender,
    time::{Duration, SystemTime},
};

/// The socket caller's time budget starts before the window receives
/// the command. A slow window must not renew an expired request.
pub struct ControlReply {
    pub channel: Sender<Value>,
    pub deadline: SystemTime,
}

impl ControlReply {
    pub fn new(channel: Sender<Value>, timeout: Duration) -> Self {
        Self {
            channel,
            deadline: SystemTime::now() + timeout,
        }
    }
}

/// What mods ask of the window.
pub enum Request {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    EditBrowser(u64),
    #[cfg(target_os = "linux")]
    LaunchBrowser {
        /// An explicit launch must still belong to the visible Browser copy.
        copy: Option<u64>,
        choice: Value,
        url: String,
    },
    Run {
        name: String,
        args: Value,
    },
    OpenOverlay {
        id: String,
        spec: Value,
    },
    CloseOverlay {
        id: String,
    },
    /// The OS window's title; `None` restores the default.
    SetWindowTitle(Option<String>),
    /// The app icon's badge (the Dock on macOS); `None` clears it.
    SetBadge(Option<String>),
    /// A native notification a mod posts; the same tag replaces it.
    SystemNotify(gpui::SystemNotification),
    /// Takes down the notification with this system tag.
    WithdrawSystemNotification(String),
    /// Only the managed anchor can change this window's presentation.
    WhistleFullscreen {
        anchor: u64,
        generation: u64,
        target: Option<Value>,
    },
    /// Copies whose reads changed re-render.
    Changed,
    /// From `herdr-app do` / `herdr-app status`; answer on `reply`.
    Control {
        cmd: Value,
        reply: ControlReply,
    },
}

pub struct WindowRequests {
    pub host: Rc<WindowHost>,
    pub incoming: async_channel::Receiver<Request>,
}

// Only persisted shared keys fan out across windows on the UI thread.
thread_local! {
    static WINDOWS: RefCell<Vec<Weak<WindowHost>>> = const { RefCell::new(Vec::new()) };
}

pub fn request_channel(shortcuts: crate::keys::Shortcuts) -> WindowRequests {
    let (host, incoming) = WindowHost::channel(shortcuts);
    WINDOWS.with_borrow_mut(|windows| {
        windows.retain(|window| window.strong_count() > 0);
        windows.push(Rc::downgrade(&host));
    });
    WindowRequests { host, incoming }
}

pub fn set_shared(key: String, value: Value) {
    if shared_store::set(key.clone(), value) {
        WINDOWS.with_borrow_mut(|windows| {
            windows.retain(|window| {
                let Some(host) = window.upgrade() else {
                    return false;
                };
                host.snapshots.shared_changed(&key);
                host.post(Request::Changed);
                true
            })
        });
    }
}
