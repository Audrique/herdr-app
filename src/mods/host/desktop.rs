use super::{WindowHost, strings};
use crate::{
    mods::{Request, from_host, set_shared, to_host},
    workspace::{app_dir, home},
};
use herdr_shell::{HostArguments, HostError, HostModule, HostValue};
use serde_json::{Value, json};
use std::{collections::HashSet, rc::Rc};

impl WindowHost {
    pub fn agent_order(&self, available: Vec<String>) -> Vec<String> {
        let mut remaining: HashSet<_> = available.iter().map(String::as_str).collect();
        self.agent_order
            .borrow()
            .iter()
            .chain(available.iter())
            .filter(|address| remaining.remove(address.as_str()))
            .cloned()
            .collect()
    }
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

pub(super) fn bind(module: HostModule, host: Rc<WindowHost>) -> HostModule {
    let order = host.clone();
    let shortcuts = host.shortcuts.clone();
    let title = host.clone();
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
        .function("setShared", |a| {
            set_shared(a.string(0)?.to_owned(), from_host(a.value(1)?));
            Ok(HostValue::Null)
        })
        .function("setAgentOrder", move |a| {
            *order.agent_order.borrow_mut() = strings(a.get(0));
            Ok(HostValue::Null)
        })
        .function("setWindowTitle", move |a| {
            title.post(Request::SetWindowTitle(optional_text(a)?));
            Ok(HostValue::Null)
        })
        .function("setBadge", move |a| {
            host.post(Request::SetBadge(optional_text(a)?));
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
        .function("keys", move |_| {
            let list: Vec<Value> = shortcuts.listing()
                .iter()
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
        let a = WindowHost::channel(Default::default()).0;
        let b = WindowHost::channel(Default::default()).0;
        assert_eq!(a.agent_order(available()), available());
        *a.agent_order.borrow_mut() = vec!["t3".into(), "gone".into(), "t1".into(), "t3".into()];
        *b.agent_order.borrow_mut() = vec!["t2".into(), "t1".into(), "t3".into()];
        assert_eq!(a.agent_order(available()), ["t3", "t1", "t2"]);
        assert!(a.agent_order(Vec::new()).is_empty());
        assert_eq!(b.agent_order(available()), ["t2", "t1", "t3"]);
    }
}
