//! Mods: folders of JavaScript under ~/.config/herdr-app/mods that agents write and
//! Herdr runs live (gpui-shell), plus the `herdr` module they import.

pub(crate) mod check;
mod discovery;
pub use discovery::{Found, scan};

mod host;
use gpui::App;
use herdr_shell::HostValue;
use host::ModHost;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub use host::browser_closed;
pub use host::{
    agent_order, final_cleanup, note_fonts, policy_for_copy, send_command, send_command_to,
    set_shown_copies, set_whistle_owner, whistle_input, whistle_normal, whistle_owner,
};
use serde_json::{Value, json};
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Duration;

mod snapshots;
pub use snapshots::{
    panes_scrolled, publish_agents, publish_floats, publish_focused, publish_focused_selection,
    publish_layout, publish_layout_options, publish_machines, publish_pane_program_background,
    publish_panes, publish_program_backgrounds, publish_selection, publish_spaces,
    publish_terminals, publish_window, set_shared, snapshot_changed, terminal_address,
    track_pane_view, untrack_pane_view,
};
mod shared_store;
pub use shared_store::{finish_shared, shared};

#[cfg(test)]
mod tests;

/// What mods ask of the window.
pub enum Request {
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
    /// Copies whose reads changed re-render (`snapshot_changed`).
    Changed,
    /// From `herdr-app do` / `herdr-app status`; answer on `reply`.
    Control {
        cmd: Value,
        reply: std::sync::mpsc::Sender<Value>,
    },
}

static REQUESTS: OnceLock<async_channel::Sender<Request>> = OnceLock::new();

pub fn request_sender() -> Option<async_channel::Sender<Request>> {
    REQUESTS.get().cloned()
}

pub fn request(r: Request) {
    if let Some(tx) = REQUESTS.get() {
        let _ = tx.try_send(r);
    }
}

pub fn request_channel() -> async_channel::Receiver<Request> {
    let (tx, rx) = async_channel::unbounded();
    let _ = REQUESTS.set(tx);
    rx
}

thread_local! {
    static OVERLAY_SEQ: Cell<u64> = const { Cell::new(0) };
}

pub fn new_overlay_id() -> String {
    OVERLAY_SEQ.with(|s| {
        s.set(s.get() + 1);
        format!("o{}", s.get())
    })
}

/// One loaded copy of a mod: which folder, with which props.
#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    pub name: String,
    pub props: Value,
}

impl Instance {
    pub fn key(&self) -> String {
        if self.props.is_null() {
            self.name.clone()
        } else {
            format!("{}{}", self.name, self.props)
        }
    }
}

pub fn to_host(v: &Value) -> HostValue {
    match v {
        Value::Null => HostValue::Null,
        Value::Bool(b) => HostValue::Bool(*b),
        Value::Number(n) => HostValue::Number(n.as_f64().unwrap_or(0.0)),
        Value::String(s) => HostValue::Str(s.clone()),
        Value::Array(a) => HostValue::Array(a.iter().map(to_host).collect()),
        Value::Object(o) => {
            HostValue::Object(o.iter().map(|(k, v)| (k.clone(), to_host(v))).collect())
        }
    }
}

pub fn from_host(v: &HostValue) -> Value {
    match v {
        HostValue::Null => Value::Null,
        HostValue::Bool(b) => Value::Bool(*b),
        HostValue::Number(n) if n.fract() == 0.0 && n.abs() < 9e15 => Value::from(*n as i64),
        HostValue::Number(n) => serde_json::Number::from_f64(*n).map_or(Value::Null, Value::Number),
        HostValue::Str(s) => Value::String(s.clone()),
        HostValue::Array(a) => Value::Array(a.iter().map(from_host).collect()),
        HostValue::Object(o) => {
            Value::Object(o.iter().map(|(k, v)| (k.clone(), from_host(v))).collect())
        }
    }
}

/// Initialize the runtime's fixed dark palette and configured font.
pub fn init(cx: &mut App) {
    herdr_shell::init(cx);
    apply_theme(cx);
}

/// Maps the theme onto the tokens mods read through `cx.theme().colors`.
pub fn apply_theme(cx: &mut App) {
    let t = crate::workspace::settings::theme();
    let g = |k: &str| t.get(k).cloned().unwrap_or_default();
    let palette = json!({
        "background": g("background"), "foreground": g("foreground"),
        "surface": g("surface"), "surface_foreground": g("foreground"),
        "primary": g("accent"), "primary_foreground": g("accent_foreground"),
        "secondary": g("raised"), "secondary_foreground": g("foreground"),
        "muted": g("raised"), "muted_foreground": g("muted"),
        "accent": g("hover"), "accent_foreground": g("foreground"),
        "destructive": g("blocked"), "destructive_foreground": g("background"),
        "border": g("border"), "input": g("input"), "ring": g("ring"),
        "selection": g("selection"),
    });
    match serde_json::from_value::<gpui_base::ColorTokens>(palette) {
        Ok(colors) => {
            let theme = gpui_base::Theme::global_mut(cx);
            theme.appearance = gpui_base::ThemeAppearance::Dark;
            theme.tokens.colors = colors;
        }
        Err(e) => tracing::error!("theme did not map onto mod tokens: {e}"),
    }
}

pub fn handle_link(
    name: &str,
    dir: &Path,
    click: &Value,
    window: &mut gpui::Window,
    cx: &mut App,
) -> impl std::future::Future<Output = anyhow::Result<String>> + use<> {
    use std::{
        future::{Future, poll_fn},
        pin::pin,
        task::Poll,
    };
    let (_, policy) = policy_for_copy(&Instance {
        name: name.to_owned(),
        props: Value::Null,
    });
    let call = herdr_shell::ShellRuntime::call_module(
        dir,
        "link.js",
        "handleLink",
        click,
        Rc::new(policy),
        window,
        cx,
    );
    let timeout = cx.background_executor().timer(Duration::from_secs(30));
    async move {
        let mut call = pin!(call);
        let mut timeout = pin!(timeout);
        poll_fn(|cx| {
            if let Poll::Ready(result) = call.as_mut().poll(cx) {
                return Poll::Ready(result);
            }
            timeout.as_mut().poll(cx).map(|()| {
                Err(anyhow::anyhow!(
                    "The link handler did not answer within 30 seconds."
                ))
            })
        })
        .await
    }
}
