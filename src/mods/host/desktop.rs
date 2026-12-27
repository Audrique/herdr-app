use super::strings;
use crate::{
    mods::{Request, request, to_host},
    workspace::{app_dir, home},
};
use herdr_shell::{HostArguments, HostError, HostModule, HostValue};
use serde_json::{Value, json};
use std::cell::RefCell;

thread_local! {
    static AGENT_ORDER: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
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

pub(in crate::mods) fn disabled_updates() -> Value {
    json!({
        "app": { "version": env!("CARGO_PKG_VERSION"), "available": null, "ready": null,
                 "updates": false, "downloading": false, "error": null },
        "notes": [],
        "core": { "version": null, "managed": null, "ready": null, "updating": false, "error": null },
        "mode": "off", "off_because": null, "checked": null, "check_failed": false,
        "checks": false, "checking": false
    })
}

fn optional_text(a: &HostArguments) -> Result<Option<String>, HostError> {
    match a.get(0) {
        Some(v) if !v.is_null() => Ok(Some(a.string(0)?.to_owned())),
        _ => Ok(None),
    }
}

pub(super) fn bind(module: HostModule) -> HostModule {
    module
        .function("home", |_| Ok(home().to_string_lossy().into_owned().into()))
        .function("appHome", |_| {
            Ok(app_dir().to_string_lossy().into_owned().into())
        })
        .function("fonts", |_| Ok(to_host(&json!(*FONTS.lock().unwrap()))))
        // Whistle reads app.version. These bindings never report data or run an updater.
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
        .function("themes", |_| {
            Ok(to_host(&json!([{
                "name": crate::workspace::settings::THEME, "light": false, "colors": crate::workspace::settings::theme()
            }])))
        })
        .function("playSound", |a| {
            crate::workspace::settings::get().sounds.play(a.string(0)?);
            Ok(HostValue::Null)
        })
        .function("setAgentOrder", |a| {
            AGENT_ORDER.with(|s| *s.borrow_mut() = strings(a.get(0)));
            Ok(HostValue::Null)
        })
        .function("setWindowTitle", |a| {
            request(Request::SetWindowTitle(optional_text(a)?));
            Ok(HostValue::Null)
        })
        .function("setBadge", |a| {
            request(Request::SetBadge(optional_text(a)?));
            Ok(HostValue::Null)
        })
        .function("layouts", |_| {
            Ok(to_host(&json!(crate::workspace::SHIPPED)))
        })
        .function("commands", |_| Ok(to_host(&crate::commands::listing())))
        .function("theme", |_| {
            Ok(to_host(
                &serde_json::to_value(crate::workspace::settings::theme()).unwrap_or(Value::Null),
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
