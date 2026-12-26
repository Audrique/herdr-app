//! Mods: folders of JavaScript under ~/.config/herdr-app/mods that agents write and
//! Herdr runs live (gpui-shell), plus the `herdr` module they import.

pub(crate) mod check;
mod discovery;
pub use discovery::{Found, scan};
pub(crate) mod files;

use crate::core::exec::EXEC_LIMIT;
use crate::workspace::{DECLARATIONS, app_dir, home, os_home};
use gpui::App;
use herdr_shell::{
    Capabilities, ExecuteGrant, HostError, HostModule, HostObject, HostValue, NetworkGrant,
};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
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
mod lifecycle_tests;
#[cfg(test)]
mod render_tests;

thread_local! {
    static CHECKING: Cell<bool> = const { Cell::new(false) };
}

/// True while `herdr-app check` loads a mod: `init()` runs there with live
/// exec and write capabilities, so mods can see it (`herdr.checking()`) and
/// those side effects warn.
fn checking() -> bool {
    CHECKING.with(|c| c.get())
}

/// The fonts on this machine (`fonts()`): read when the window opens and
/// again when the home brings new ones.
static FONTS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn note_fonts(cx: &gpui::App) {
    // Names starting with "." are the system's private UI fonts (macOS).
    let mut names: Vec<String> = cx
        .text_system()
        .all_font_names()
        .into_iter()
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    *FONTS.lock().unwrap() = names;
}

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

thread_local! {
    static FINAL_KILLS: RefCell<Option<(std::sync::Arc<crate::core::Core>, std::time::Instant)>> = const { RefCell::new(None) };
}

/// The event loop stops before queued commands run at quit. Send final terminal
/// kills to the core now, bounded by the same deadline as the mod's cleanup.
pub fn final_cleanup(
    core: std::sync::Arc<crate::core::Core>,
    deadline: std::time::Instant,
    body: impl FnOnce(),
) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            FINAL_KILLS.with_borrow_mut(|slot| {
                slot.take();
            });
        }
    }
    FINAL_KILLS.with_borrow_mut(|slot| {
        assert!(slot.is_none(), "nested final cleanup");
        *slot = Some((core, deadline));
    });
    let _reset = Reset;
    body();
}

/// Navigation order set by the mod that lists agents, with stale entries removed and new agents appended.
pub fn agent_order(available: Vec<String>) -> Vec<String> {
    AGENT_ORDER.with(|s| {
        let mut order = Vec::new();
        for addr in s.borrow().iter().chain(available.iter()) {
            if available.contains(addr) && !order.contains(addr) {
                order.push(addr.clone());
            }
        }
        order
    })
}

pub fn request_sender() -> Option<async_channel::Sender<Request>> {
    REQUESTS.get().cloned()
}

pub fn request(r: Request) {
    if let Some(tx) = REQUESTS.get() {
        let _ = tx.try_send(r);
    }
}

thread_local! {
    static AGENT_ORDER: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Where key commands for each loaded copy go: (copy, mod, sender).
    static COMMANDS: RefCell<Vec<(u64, String, async_channel::Sender<String>)>> = const { RefCell::new(Vec::new()) };
    /// The copies on screen: only they get commands (a hidden copy kept alive must
    /// not act on the person's keys).
    static SHOWN_COPIES: RefCell<std::collections::HashSet<u64>> = RefCell::new(std::collections::HashSet::new());
    static COPY_SEQ: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static OVERLAY_SEQ: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

struct WhistleInput {
    copy: u64,
    navigation: Value,
    requests: Vec<Request>,
}
thread_local! {
    static WHISTLE_OWNER: Cell<Option<(u64, bool)>> = const { Cell::new(None) };
    static WHISTLE_INPUT: RefCell<Option<WhistleInput>> = const { RefCell::new(None) };
}

pub fn set_whistle_owner(copy: Option<u64>) {
    WHISTLE_OWNER.with(|owner| {
        if owner.get().map(|(id, _)| id) != copy {
            owner.set(copy.map(|id| (id, false)));
        }
    });
}

pub fn whistle_owner() -> Option<u64> {
    WHISTLE_OWNER.with(|owner| owner.get().map(|(id, _)| id))
}

pub fn whistle_normal() -> bool {
    WHISTLE_OWNER.with(|owner| owner.get().is_some_and(|(_, normal)| normal))
}

// Keep the anchor's commands and overlay changes in physical key order. An
// editor opened by one keystroke must own the next one, even before a paint.
// Other copies and asynchronous calls still use the ordinary request queue.
fn input_request(copy: u64, effect: Request) {
    WHISTLE_INPUT.with_borrow_mut(|input| {
        if let Some(input) = input
            && input.copy == copy
        {
            input.requests.push(effect);
        } else {
            request(effect);
        }
    });
}

pub fn whistle_input<R>(
    copy: u64,
    navigation: Value,
    dispatch: impl FnOnce() -> R,
) -> (R, Vec<Request>) {
    WHISTLE_INPUT.with_borrow_mut(|input| {
        *input = Some(WhistleInput {
            copy,
            navigation,
            requests: Vec::new(),
        })
    });
    let result = dispatch();
    let input = WHISTLE_INPUT.with_borrow_mut(Option::take).unwrap();
    (result, input.requests)
}

/// Delivers `command` to every shown copy of `mod`. Returns whether any listens.
pub fn send_command(name: &str, command: &str) -> bool {
    let shown = SHOWN_COPIES.with(|s| s.borrow().clone());
    COMMANDS.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|(_, _, tx)| !tx.is_closed());
        let mut any = false;
        for (copy, p, tx) in c.iter() {
            if p == name && shown.contains(copy) {
                any |= tx.try_send(command.to_owned()).is_ok();
            }
        }
        any
    })
}

/// Delivers `command` to one shown copy (the block given the keyboard, not
/// every copy of its mod).
pub fn send_command_to(copy: u64, command: &str) -> bool {
    if !SHOWN_COPIES.with(|s| s.borrow().contains(&copy)) {
        return false;
    }
    send_to_copy(copy, command)
}

/// A hidden utility can keep the same JS instance. Release its editor guard
/// even if this session ended because another panel replaced it.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub fn browser_closed(copy: u64) {
    send_to_copy(copy, "native-closed");
}

fn send_to_copy(copy: u64, command: &str) -> bool {
    COMMANDS.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|(_, _, tx)| !tx.is_closed());
        c.iter()
            .any(|(id, _, tx)| *id == copy && tx.try_send(command.to_owned()).is_ok())
    })
}

/// The copies on screen now (`prepare_load` numbers them).
pub fn set_shown_copies(copies: std::collections::HashSet<u64>) {
    SHOWN_COPIES.with(|s| *s.borrow_mut() = copies);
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

fn strings(v: Option<&HostValue>) -> Vec<String> {
    v.and_then(HostValue::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn opt_str(v: Option<&HostValue>, key: &str) -> Option<String> {
    v.and_then(|o| o.get(key))
        .and_then(HostValue::as_str)
        .map(str::to_owned)
}

const EXEC_MAX: Duration = Duration::from_secs(600);

fn exec_limit(options: Option<&HostValue>) -> Result<Duration, HostError> {
    match options.and_then(|o| o.get("timeout")) {
        // `timeout: undefined` reaches here as Null: both mean the default, as omitting it does.
        None | Some(HostValue::Null) => Ok(EXEC_LIMIT),
        Some(HostValue::Number(ms)) if ms.is_finite() && *ms > 0.0 => Ok(Duration::from_secs_f64(
            ms.min(EXEC_MAX.as_millis() as f64) / 1000.0,
        )),
        _ => Err(HostError::new(
            "timeout must be a positive number of milliseconds",
        )),
    }
}

/// The agents a machine can start (`knownAgents()`), asked at most once a minute.
fn known_agents(on: Option<String>, list: Vec<Value>) -> Result<Value, String> {
    type InstalledCache =
        std::collections::HashMap<Option<String>, (std::time::Instant, Vec<String>, Vec<String>)>;
    static SEEN: std::sync::Mutex<Option<InstalledCache>> = std::sync::Mutex::new(None);
    let commands: Vec<String> = list
        .iter()
        .filter_map(|a| a["run"][0].as_str().map(str::to_owned))
        .collect();
    let cached = SEEN.lock().ok().and_then(|s| {
        s.as_ref()?
            .get(&on)
            .filter(|(at, checked, _)| at.elapsed().as_secs() < 60 && checked == &commands)
            .map(|(_, _, v)| v.clone())
    });
    let have = if let Some(cached) = cached {
        cached
    } else {
        let found = crate::workspace::programs::installed(&commands, on.as_deref())?;
        if let Ok(mut s) = SEEN.lock() {
            s.get_or_insert_with(std::collections::HashMap::new).insert(
                on.clone(),
                (std::time::Instant::now(), commands, found.clone()),
            );
        }
        found
    };
    Ok(Value::Array(
        list.into_iter()
            .map(|mut a| {
                let run = a["run"][0].as_str().unwrap_or_default().to_owned();
                a["installed"] = json!(have.contains(&run));
                a
            })
            .collect(),
    ))
}

fn exec_future(
    command: String,
    args: Vec<String>,
    cwd: Option<String>,
    on: Option<String>,
    limit: Duration,
) -> impl std::future::Future<Output = Result<HostValue, HostError>> + Send {
    let (tx, rx) = async_channel::bounded(1);
    let run = move || {
        let r = crate::core::exec::run(&command, &args, cwd, on.as_deref(), limit);
        let _ = tx.send_blocking(r);
    };
    #[cfg(not(test))]
    std::thread::spawn(run);
    // GPUI tests cannot be woken from a foreign thread. Queue the real result
    // before polling the receiver, without changing production dispatch.
    #[cfg(test)]
    run();
    async move {
        let crate::core::exec::Output {
            code,
            stdout,
            stderr,
        } = rx
            .recv()
            .await
            .map_err(|_| HostError::new("the command was lost"))?
            .map_err(HostError::new)?;
        Ok(HostObject::new()
            .field("code", code as f64)
            .field("stdout", stdout)
            .field("stderr", stderr)
            .into())
    }
}

fn disabled_updates() -> Value {
    json!({
        "app": { "version": env!("CARGO_PKG_VERSION"), "available": null, "ready": null,
                 "updates": false, "downloading": false, "error": null },
        "notes": [],
        "core": { "version": null, "managed": null, "ready": null, "updating": false, "error": null },
        "mode": "off", "off_because": null, "checked": null, "check_failed": false,
        "checks": false, "checking": false
    })
}

fn module(inst: Instance, copy: u64) -> HostModule {
    let props = inst.props;
    let (cmd_tx, commands) = async_channel::unbounded::<String>();
    COMMANDS.with_borrow_mut(|commands| {
        commands.retain(|(_, _, tx)| !tx.is_closed());
        commands.push((copy, inst.name.clone(), cmd_tx));
    });
    let clicks = std::cell::OnceCell::new();
    let click_mod = inst.name.clone();
    let (notify_as, withdraw_as) = (inst.name.clone(), inst.name.clone());
    let module = snapshots::bind(HostModule::new("herdr"),copy,&props)
        .async_function("exec", |a| {
            let command = a.string(0)?.to_owned();
            if checking() {
                tracing::warn!("check: mod exec'd `{command}`; the child runs for real");
            }
            Ok(exec_future(
                command,
                strings(a.get(1)),
                opt_str(a.get(2), "cwd"),
                opt_str(a.get(2), "on"),
                exec_limit(a.get(2))?,
            ))
        })
        .async_function("readTextFile", |a| {
            let path = a.string(0)?.to_owned();
            let on = opt_str(a.get(1), "on");
            let read = crate::mods::files::read_text(on, path);
            Ok(async move {
                let text = read
                    .recv()
                    .await
                    .map_err(|e| HostError::new(e.to_string()))?
                    .map_err(HostError::new)?;
                Ok(text.map(HostValue::from).unwrap_or(HostValue::Null))
            })
        })
        .async_function("writeTextFile", |a| {
            let expected = a.get(2).and_then(|v| match v {
                HostValue::Str(s) => Some(s.clone()),
                _ => None,
            });
            let path = a.string(0)?.to_owned();
            if checking() {
                tracing::warn!("check: mod wrote `{path}`; the write lands for real");
            }
            Ok(crate::mods::files::write_text(
                path,
                a.string(1)?.to_owned(),
                expected,
            ))
        })
        .async_function("hc", |a| {
            if checking() {
                tracing::warn!("check: mod called hc; it runs for real");
            }
            Ok(exec_future(
                "hc".into(),
                strings(a.get(0)),
                None,
                None,
                EXEC_LIMIT,
            ))
        })
        .function("checking", |_| Ok(HostValue::Bool(checking())))
        .function("home", |_| Ok(home().to_string_lossy().into_owned().into()))
        .function("appHome", |_| {
            Ok(app_dir().to_string_lossy().into_owned().into())
        })
        .function("fonts", |_| Ok(to_host(&json!(*FONTS.lock().unwrap()))))
        // Keep the published host interface usable by installed mods. Whistle
        // checks app.version. No report, updater, clipboard read or sender runs.
        .function("updates", |_| Ok(to_host(&disabled_updates())))
        .function("presentUpdateNotes", |_| Ok(HostValue::Null))
        .function("telemetry", |_| Ok(HostValue::Null))
        .function("feedbackPreview", |_| {
            Ok(to_host(&json!({ "body": null, "available": false })))
        })
        .function("feedbackPasteImage", |_| Ok(HostValue::Null))
        .function("feedbackAttachImages", |_| Ok(to_host(&json!([]))))
        .async_function("feedbackPickImages", |_| {
            Ok(async { Ok(to_host(&json!([]))) })
        })
        .function("feedbackClearImages", |_| Ok(HostValue::Null))
        .async_function("sendFeedback", |_| {
            Ok(async { Ok(HostValue::Str("Feedback is disabled".into())) })
        })
        .async_function("knownAgents", |a| {
            let on = opt_str(a.get(0), "on");
            // The table is loaded on the window thread; workers have only defaults.
            let list = crate::workspace::programs::startable();
            let (tx, rx) = async_channel::bounded(1);
            std::thread::spawn(move || {
                let _ = tx.send_blocking(known_agents(on, list));
            });
            Ok(async move {
                let agents = rx
                    .recv()
                    .await
                    .map_err(|_| HostError::new("the agent check was lost"))?
                    .map_err(HostError::new)?;
                Ok(to_host(&agents))
            })
        })
        .async_function("pickFolder", |a| {
            let prompt = a
                .get(0)
                .map(from_host)
                .and_then(|v| v.get("prompt").and_then(Value::as_str).map(str::to_owned))
                .unwrap_or_else(|| "Open".into());
            let picked = herdr_shell::with_current_app(|cx| {
                cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some(prompt.into()),
                })
            })
            .ok_or_else(|| HostError::new("no window to pick from"))?;
            Ok(async move {
                let path = picked
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .flatten()
                    .and_then(|p| p.into_iter().next());
                let Some(path) = path else {
                    return Ok(HostValue::Null);
                };
                let (tx, rx) = async_channel::bounded(1);
                std::thread::spawn(move || {
                    let _ = tx.send_blocking(crate::platform::wsl::linux_path_if_active(&path));
                });
                let path = rx
                    .recv()
                    .await
                    .map_err(|e| HostError::new(e.to_string()))?
                    .map_err(HostError::new)?;
                Ok(HostValue::Str(path))
            })
        })
        .async_function("pickFiles", |a| {
            let options = a.get(0);
            let prompt = opt_str(options, "prompt").unwrap_or_else(|| "Open".into());
            let multiple = options
                .and_then(|o| o.get("multiple"))
                .and_then(HostValue::as_bool)
                .unwrap_or(false);
            let picked = herdr_shell::with_current_app(|cx| {
                cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple,
                    prompt: Some(prompt.into()),
                })
            })
            .ok_or_else(|| HostError::new("no window to pick from"))?;
            Ok(async move {
                let paths = picked
                    .await
                    .map_err(|_| HostError::new("the file picker was lost"))?
                    .map_err(|error| HostError::new(error.to_string()))?;
                picked_files(paths)
            })
        })
        .function("themes", |_| {
            Ok(to_host(&json!([{
                "name": crate::workspace::settings::THEME, "light": false, "colors": &*crate::workspace::settings::theme()
            }])))
        })
        .function("playSound", |a| {
            crate::platform::sound::play(a.string(0)?);
            Ok(HostValue::Null)
        })
        .function("whistleKeybindings", move |_| {
            if whistle_owner() != Some(copy) {
                return Ok(HostValue::Null);
            }
            Ok(crate::keys::source::snapshot()
                .map(|doc| to_host(&doc))
                .unwrap_or(HostValue::Null))
        })
        .function("whistleInputMode", move |a| {
            let mode = WHISTLE_OWNER.with(|owner| {
                let (id, current) = owner.get().filter(|(id, _)| *id == copy)?;
                let normal = a.get(0).and_then(HostValue::as_bool).unwrap_or(current);
                owner.set(Some((id, normal)));
                Some(if normal { "whistle" } else { "type" })
            });
            Ok(mode.map(HostValue::from).unwrap_or(HostValue::Null))
        })
        .function("whistlePaneNavigation", move |_| {
            Ok(WHISTLE_INPUT.with_borrow(|input| {
                input
                    .as_ref()
                    .filter(|input| input.copy == copy)
                    .map(|input| to_host(&input.navigation))
                    .unwrap_or(HostValue::Null)
            }))
        })
        .function("run", move |a| {
            let name = a.string(0)?.to_owned();
            let args = a.get(1).map(from_host).unwrap_or(Value::Null);
            if let Some(command) = crate::commands::find(&name) {
                crate::commands::validate_args(command, &args).map_err(HostError::new)?;
            }
            let final_kill = (name == "terminal.kill")
                .then(|| FINAL_KILLS.with_borrow(Clone::clone))
                .flatten();
            if let Some((core, deadline)) = final_kill {
                if let Err(error) = core.call_timeout(
                    &name,
                    args,
                    deadline.saturating_duration_since(std::time::Instant::now()),
                ) {
                    tracing::warn!("final terminal.kill: {error:#}");
                }
            } else {
                input_request(copy, Request::Run { name, args });
            }
            Ok(HostValue::Null)
        })
        .function("setAgentOrder", |a| {
            AGENT_ORDER.with(|s| *s.borrow_mut() = strings(a.get(0)));
            Ok(HostValue::Null)
        })
        .function("setWindowTitle", |a| {
            let title = match a.get(0) {
                Some(v) if !v.is_null() => Some(a.string(0)?.to_owned()),
                _ => None,
            };
            request(Request::SetWindowTitle(title));
            Ok(HostValue::Null)
        })
        .function("setBadge", |a| {
            let text = match a.get(0) {
                Some(v) if !v.is_null() => Some(a.string(0)?.to_owned()),
                _ => None,
            };
            request(Request::SetBadge(text));
            Ok(HostValue::Null)
        })
        .function("systemNotify", move |a| {
            let n = from_host(a.value(0)?);
            let field = |k: &str| {
                n.get(k)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            let (tag, title) = (field("tag"), field("title"));
            if tag.is_empty() || title.is_empty() {
                return Err(HostError::new("systemNotify needs { tag, title }"));
            }
            request(Request::SystemNotify(crate::platform::notifications::notification(
                &notify_as,
                &tag,
                title,
                field("body"),
            )));
            Ok(HostValue::Null)
        })
        .function("withdrawSystemNotification", move |a| {
            request(Request::WithdrawSystemNotification(
                crate::platform::notifications::system_tag(&withdraw_as, a.string(0)?),
            ));
            Ok(HostValue::Null)
        })
        .function("layouts", |_| {
            Ok(to_host(&json!(crate::workspace::SHIPPED)))
        })
        .function("commands", |_| {
            let list: Vec<Value> = crate::commands::COMMANDS
                .iter()
                .map(|c| {
                    let args: Vec<Value> = c
                        .args
                        .iter()
                        .map(|a| json!({ "name": a.name, "required": a.required }))
                        .collect();
                    json!({ "name": c.name, "args": args, "about": c.about })
                })
                .collect();
            Ok(to_host(&Value::Array(list)))
        })
        .function("theme", |_| {
            Ok(to_host(
                &serde_json::to_value(&*crate::workspace::settings::theme()).unwrap_or(Value::Null),
            ))
        })
        .function("settings", |_| {
            Ok(to_host(
                &serde_json::to_value(&*crate::workspace::settings::get()).unwrap_or(Value::Null),
            ))
        })
        .function("keys", |_| {
            let list: Vec<Value> = crate::keys::listing()
                .into_iter()
                .map(|(s, k, a)| json!({ "section": s, "keys": k, "action": a }))
                .collect();
            Ok(to_host(&Value::Array(list)))
        })
        .function("openOverlay", move |a| {
            let mut spec = from_host(a.value(0)?);
            if spec.get("mod").is_none()
                && let Some(old) = spec.get("piece").cloned()
            {
                spec["mod"] = old;
            }
            if spec.get("mod").and_then(Value::as_str).is_none()
                && !spec.get("layout").is_some_and(Value::is_object)
            {
                return Err(HostError::new(
                    "openOverlay needs { mod: \"<folder>\" } or { layout: {...} }",
                ));
            }
            let id = new_overlay_id();
            input_request(
                copy,
                Request::OpenOverlay {
                    id: id.clone(),
                    spec,
                },
            );
            Ok(id.into())
        })
        .function("closeOverlay", move |a| {
            input_request(
                copy,
                Request::CloseOverlay {
                    id: a.string(0)?.to_owned(),
                },
            );
            Ok(HostValue::Null)
        })
        .function("notify", |a| {
            let id = new_overlay_id();
            let n = from_host(a.value(0)?);
            request(Request::OpenOverlay {
                id: id.clone(),
                spec: json!({ "kind": "toast", "notification": n }),
            });
            Ok(id.into())
        })
        .function("props", move |_| Ok(to_host(&props)))
        .cancellable_async_function("watchFolder", HostValue::Array(vec![]), |a| {
            let path = a.string(0)?.to_owned();
            let executor = if crate::platform::wsl::active().is_some() {
                Some(
                    herdr_shell::with_current_app(|cx| cx.background_executor().clone())
                        .ok_or_else(|| HostError::new("no app to watch folders"))?,
                )
            } else {
                None
            };
            Ok(async move {
                let watch = crate::workspace::watch::next_change(path);
                let result = match executor {
                    Some(executor) => executor.spawn(watch).await,
                    None => watch.await,
                };
                result.map(|v| to_host(&json!(v))).map_err(HostError::new)
            })
        })
        .async_function("nextCommand", move |_| {
            let rx = commands.clone();
            Ok(async move {
                rx.recv()
                    .await
                    .map(HostValue::Str)
                    .map_err(|_| HostError::new("herdr-app is shutting down"))
            })
        })
        .async_function("nextSystemNotificationClick", move |_| {
            let rx = clicks
                .get_or_init(|| crate::platform::notifications::listen(&click_mod))
                .clone();
            Ok(async move {
                let tag = rx
                    .recv()
                    .await
                    .map_err(|_| HostError::new("herdr-app is shutting down"))?;
                Ok(HostObject::new().field("tag", tag).into())
            })
        });
    module.declarations(DECLARATIONS)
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

fn capabilities() -> Capabilities {
    let mut read_roots = vec![home()];
    if crate::platform::wsl::active().is_some() {
        read_roots.push(os_home());
    }
    Capabilities::new()
        .read_roots(read_roots)
        .write_roots([app_dir()])
        .execute(ExecuteGrant::Unrestricted)
        .network(NetworkGrant::Unrestricted)
        .storage(true)
        .clipboard_read(true)
        .clipboard_write(true)
}

/// What mods may touch, and the `herdr` module they import.
pub fn install_policy() -> async_channel::Receiver<Request> {
    register_host();
    let (tx, rx) = async_channel::unbounded();
    let _ = REQUESTS.set(tx);
    rx
}

fn register_host() {
    herdr_shell::policy::update_default(|p| {
        p.with_capabilities(capabilities())
            .with_host_module(module(
                Instance {
                    name: String::new(),
                    props: Value::Null,
                },
                0,
            ))
            .expect("herdr module is valid")
    });
}

/// Gives the next mod copy to load a policy of its own: its `herdr` module
/// (its props, its identity) and its localStorage file. The shell hands every
/// view a copy of the default, so each copy needs a fresh policy for its host
/// module. Persistent storage is shared by path.
/// Readies the next load of `inst`; returns the copy's number (for commands).
pub fn prepare_load(inst: &Instance) -> u64 {
    let (copy, policy) = mod_policy(inst);
    herdr_shell::policy::set_default(policy);
    copy
}

fn mod_policy(inst: &Instance) -> (u64, herdr_shell::policy::Policy) {
    let copy = COPY_SEQ.with(|s| {
        s.set(s.get() + 1);
        s.get()
    });
    let path = crate::workspace::mod_store_path(&app_dir(), &inst.name, &inst.props);
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    let policy = herdr_shell::policy::Policy::new()
        .with_application(inst.key())
        .with_capabilities(capabilities())
        .with_shared_storage_path(path)
        .with_host_module(module(inst.clone(), copy))
        .expect("herdr module is valid");
    (copy, policy)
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
    let (_, policy) = mod_policy(&Instance {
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

fn picked_files(paths: Option<Vec<PathBuf>>) -> herdr_shell::HostResult {
    let Some(paths) = paths.filter(|paths| !paths.is_empty()) else {
        return Ok(HostValue::Null);
    };
    paths
        .into_iter()
        .map(|path| {
            path.into_os_string()
                .into_string()
                .map(HostValue::Str)
                .map_err(|_| HostError::new("a selected file path is not valid UTF-8"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(HostValue::Array)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whistle_dispatch_keeps_overlay_focus_changes_in_command_order() {
        let (_, effects) = whistle_input(7, Value::Null, || {
            input_request(
                7,
                Request::Run {
                    name: "pane.focus".into(),
                    args: Value::Null,
                },
            );
            input_request(
                7,
                Request::OpenOverlay {
                    id: "edit".into(),
                    spec: json!({"mod": "nix-space-edit"}),
                },
            );
            input_request(7, Request::CloseOverlay { id: "edit".into() });
        });
        assert!(matches!(effects.as_slice(), [
            Request::Run { name, .. },
            Request::OpenOverlay { id, .. },
            Request::CloseOverlay { id: closed },
        ] if name == "pane.focus" && id == "edit" && closed == id));
        assert!(WHISTLE_INPUT.with_borrow(|input| input.is_none()));
    }

    #[test]
    fn an_input_selection_uses_the_theme_selection_colour() {
        let mut tokens = gpui_base::SemanticThemeTokens::default();
        tokens.colors.accent = gpui::hsla(0.1, 0.5, 0.5, 1.0);
        tokens.colors.selection = gpui::hsla(0.6, 0.5, 0.5, 0.3);

        let style = gpui_base::input::InputEditorStyle::default().resolved(&tokens);

        assert_eq!(style.selection, tokens.colors.selection);
    }

    #[test]
    fn picked_files_keep_the_pickers_order_and_cancel_is_null() {
        let picked = picked_files(Some(vec!["/b/2.txt".into(), "/a/1.txt".into()])).unwrap();
        assert_eq!(from_host(&picked), json!(["/b/2.txt", "/a/1.txt"]));
        assert_eq!(picked_files(None).unwrap(), HostValue::Null);
        assert_eq!(picked_files(Some(vec![])).unwrap(), HostValue::Null);
    }

    #[cfg(unix)]
    #[test]
    fn picked_files_rejects_a_path_that_would_name_a_different_file_after_conversion() {
        use std::os::unix::ffi::OsStringExt;

        let exact = "/a/bad-\u{fffd}.txt";
        let invalid = std::ffi::OsString::from_vec(b"/a/bad-\xff.txt".to_vec());
        let picked = picked_files(Some(vec![exact.into()])).unwrap();
        assert_eq!(from_host(&picked), json!([exact]));
        assert!(picked_files(Some(vec![exact.into(), invalid.into()])).is_err());
    }

    #[test]
    fn exec_timeout_defaults_caps_and_rejects_invalid_values() {
        assert_eq!(exec_limit(None).unwrap(), EXEC_LIMIT);
        assert_eq!(
            exec_limit(Some(
                &HostObject::new().field("timeout", HostValue::Null).into()
            ))
            .unwrap(),
            EXEC_LIMIT
        );
        let options = |ms| HostObject::new().field("timeout", ms).into();
        assert_eq!(
            exec_limit(Some(&options(1250.0))).unwrap(),
            Duration::from_millis(1250)
        );
        assert_eq!(exec_limit(Some(&options(900_000.0))).unwrap(), EXEC_MAX);
        for ms in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(exec_limit(Some(&options(ms))).is_err());
        }
        assert!(exec_limit(Some(&HostObject::new().field("timeout", "30").into())).is_err());
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn exec_returns_real_output_and_errors_under_the_test_scheduler(
        _cx: &mut gpui::TestAppContext,
    ) {
        let result = exec_future(
            "sh".into(),
            vec!["-c".into(), "printf out; printf err >&2; exit 7".into()],
            None,
            None,
            EXEC_LIMIT,
        )
        .await
        .unwrap();
        assert!(matches!(result.get("code"), Some(HostValue::Number(7.0))));
        assert!(matches!(result.get("stdout"), Some(HostValue::Str(s)) if s == "out"));
        assert!(matches!(result.get("stderr"), Some(HostValue::Str(s)) if s == "err"));
        assert!(
            exec_future(
                "herdr_test_missing_command_638".into(),
                vec![],
                None,
                None,
                EXEC_LIMIT
            )
            .await
            .is_err()
        );
        let error = exec_future(
            "sh".into(),
            vec!["-c".into(), "sleep 0.15; printf late".into()],
            None,
            None,
            Duration::from_millis(30),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("0.03 s"), "{error}");
    }

    #[test]
    fn loading_copies_reclaims_closed_command_channels_without_dispatch() {
        std::thread::spawn(|| {
            let inst = Instance {
                name: "test".into(),
                props: Value::Null,
            };
            let live = module(inst.clone(), 1);
            for copy in 2..102 {
                drop(module(inst.clone(), copy));
                COMMANDS.with_borrow(|commands| assert!(commands.len() <= 2));
            }
            drop(live);
            let last = module(inst, 102);
            COMMANDS.with_borrow(|commands| assert_eq!(commands.len(), 1));
            drop(last);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn keyboard_focus_is_opt_in_and_commands_only_reach_the_shown_copy() {
        for metadata in [json!({}), json!({"focusable": false})] {
            assert!(
                !serde_json::from_value::<discovery::Hint>(metadata)
                    .unwrap()
                    .focusable
            );
        }
        assert!(
            serde_json::from_value::<discovery::Hint>(json!({"focusable": true}))
                .unwrap()
                .focusable
        );

        let (first_tx, first) = async_channel::unbounded();
        let (second_tx, second) = async_channel::unbounded();
        let (hidden_tx, hidden) = async_channel::unbounded();
        COMMANDS.with_borrow_mut(|c| {
            *c = vec![
                (1, "same-mod".into(), first_tx),
                (2, "same-mod".into(), second_tx),
                (3, "same-mod".into(), hidden_tx),
            ]
        });
        set_shown_copies([1, 2].into());
        assert!(send_command_to(2, "focus"));
        assert_eq!(second.try_recv().unwrap(), "focus");
        assert!(first.is_empty());
        assert!(hidden.is_empty());
        assert!(!send_command_to(3, "focus"));
        assert!(!send_command_to(99, "focus"));
        // Existing mod key bindings still broadcast to every shown copy.
        assert!(send_command("same-mod", "existing-key"));
        assert_eq!(first.try_recv().unwrap(), "existing-key");
        assert_eq!(second.try_recv().unwrap(), "existing-key");
        assert!(hidden.is_empty());
        COMMANDS.with_borrow_mut(Vec::clear);
        set_shown_copies(Default::default());
    }

    #[cfg(unix)]
    #[test]
    fn known_agents_uses_snapshot_and_refreshes_changed_commands() {
        let snapshot = vec![json!({"key": "claude", "run": ["herdr_issue57_not_installed"]})];
        let first = std::thread::spawn(move || known_agents(None, snapshot))
            .join()
            .unwrap()
            .unwrap();
        assert_eq!(first[0]["run"], json!(["herdr_issue57_not_installed"]));
        assert_eq!(first[0]["installed"], false);
        let snapshot = vec![
            json!({"key": "claude", "run": ["printf"]}),
            json!({"key": "claude-alt", "run": ["printf"]}),
        ];
        let next = std::thread::spawn(move || known_agents(None, snapshot))
            .join()
            .unwrap()
            .unwrap();
        assert_eq!(next.as_array().unwrap().len(), 2);
        assert_eq!(next[0]["installed"], true);
        assert_eq!(next[1]["key"], "claude-alt");
        assert_eq!(next[1]["installed"], true);
    }

    #[test]
    fn navigation_follows_mod_order() {
        let available = || vec!["t1".into(), "t2".into(), "t3".into()];
        AGENT_ORDER.with(|s| s.borrow_mut().clear());
        assert_eq!(agent_order(available()), available());
        AGENT_ORDER
            .with(|s| *s.borrow_mut() = vec!["t3".into(), "gone".into(), "t1".into(), "t3".into()]);
        assert_eq!(agent_order(available()), vec!["t3", "t1", "t2"]);
        assert!(agent_order(Vec::new()).is_empty());
        AGENT_ORDER.with(|s| *s.borrow_mut() = vec!["t2".into(), "t1".into(), "t3".into()]);
        assert_eq!(agent_order(available()), vec!["t2", "t1", "t3"]);
        AGENT_ORDER.with(|s| s.borrow_mut().clear());
    }
}
