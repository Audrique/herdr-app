use crate::layout::{Content, Node};
use crate::mods;
use crate::mods::Instance;
use crate::window::input::movable;
use crate::window::render::overlays::overlay_layout;
use crate::window::{AppWindow, Overlay, OverlayKind};
use crate::workspace::settings;
use gpui::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub(in crate::window) fn mod_overlay(dir: &std::path::Path) -> Value {
    let meta: Value = std::fs::read_to_string(dir.join("mod.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    meta.get("overlay")
        .cloned()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

pub(in crate::window) fn terminal_menu_spec(
    name: &str,
    defaults: &Value,
    tab: &str,
    target: Value,
) -> Value {
    json!({ "mod": name, "kind": "popup",
        "width": defaults.get("width").and_then(Value::as_f64).unwrap_or(220.0),
        "height": defaults.get("height").and_then(Value::as_f64).unwrap_or(260.0),
        "props": { "tab": tab, "target": target } })
}

fn num_in(v: &Value, k: &str) -> f32 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32
}

impl AppWindow {
    /// The layout's notification mod (`"toast"` on the root), else the shipped `toast`.
    fn toast_mod(&self) -> &str {
        let requested = self.chrome.toast.as_deref().unwrap_or("toast");
        if self.view_mod(requested).is_some() {
            requested
        } else {
            tracing::warn!(mod_name = requested, "toast mod not found; using toast");
            "toast"
        }
    }

    pub(in crate::window) fn info_notice(
        &mut self,
        title: &str,
        body: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let spec =
            json!({"kind":"toast", "notification":{"title":title,"body":body,"level":"info"}});
        self.open_overlay(mods::new_overlay_id(), spec, window, cx);
    }

    pub(in crate::window) fn error_notice(
        &mut self,
        title: &str,
        body: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let spec =
            json!({"kind":"toast", "notification":{"title":title, "body":body, "level":"error"}});
        self.open_overlay(mods::new_overlay_id(), spec, window, cx);
    }

    pub(in crate::window) fn open_overlay(
        &mut self,
        id: String,
        spec: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kind = match spec.get("kind").and_then(Value::as_str) {
            Some("popup") => OverlayKind::Popup,
            Some("toast") => OverlayKind::Toast,
            Some("window") => OverlayKind::Window,
            _ => OverlayKind::Dialog,
        };
        if kind == OverlayKind::Toast
            && self.person.notifications == settings::NotificationDelivery::System
        {
            let note = &spec["notification"];
            let tag = format!("{}{id}", self.notification_prefix);
            self.take_notification_action(&id);
            // The platform only reports clicks. Bound the history of alerts that can still run an action.
            if self.notification_actions.len() == 256
                && let Some((old_id, _)) = self.notification_actions.pop_front()
            {
                cx.dismiss_system_notification(&format!("{}{old_id}", self.notification_prefix))
                    .detach();
            }
            self.notification_actions
                .push_back((id, note["action"].clone()));
            cx.show_system_notification(gpui::SystemNotification {
                tag: tag.into(),
                title: note["title"].as_str().unwrap_or_default().to_owned().into(),
                body: note["body"].as_str().unwrap_or_default().to_owned().into(),
                actions: Vec::new(),
            });
            return;
        }
        let key = spec
            .get("key")
            .and_then(Value::as_str)
            .filter(|k| !k.is_empty() && kind == OverlayKind::Window)
            .map(str::to_owned);
        // One window per name: opening it again replaces it, in its place.
        let mut place = key.as_deref().and_then(movable::place_of);
        if let Some(k) = &key
            && let Some(old) = self
                .overlays
                .iter()
                .find(|o| o.key.as_ref() == Some(k))
                .map(|o| (o.id.clone(), o.place))
        {
            place = old.1.or(place);
            self.remove_overlay(&old.0, window, cx);
        }
        let layout = spec
            .get("layout")
            .filter(|_| kind != OverlayKind::Toast)
            .and_then(|l| match serde_json::from_value::<Node>(l.clone()) {
                Ok(n) => Some(overlay_layout(n, &id)),
                Err(e) => {
                    tracing::warn!("overlay layout: {e}");
                    None
                }
            });
        let (name, mut props) = if kind == OverlayKind::Toast {
            (
                self.toast_mod().to_owned(),
                spec.get("notification").cloned().unwrap_or(Value::Null),
            )
        } else {
            (
                spec.get("mod")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                spec.get("props").cloned().unwrap_or(json!({})),
            )
        };
        if !props.is_object() {
            props = json!({});
        }
        props["overlay"] = json!(id);
        let num = |k: &str, d: f32| spec.get(k).and_then(Value::as_f64).map_or(d, |v| v as f32);
        let bundled_toast = kind == OverlayKind::Toast && name == "toast";
        let fit_toast = bundled_toast && spec.get("height").and_then(Value::as_f64).is_none();
        if bundled_toast {
            props["fitHeight"] = json!(fit_toast);
        }
        let size = match kind {
            OverlayKind::Toast => size(340.0, if fit_toast { 0.85 } else { num("height", 72.0) }),
            // No size: as big as its content (0 = unset).
            OverlayKind::Window => size(num("width", 0.0), num("height", 0.0)),
            // No height: as tall as the content, up to most of the window.
            _ => size(num("width", 420.0), num("height", 0.85)),
        };
        let at = match spec.get("at") {
            Some(v) if v.get("x").is_some() => point(px(num_in(v, "x")), px(num_in(v, "y"))),
            _ => self.pointer,
        };
        let top =
            (spec.get("at").and_then(Value::as_str) == Some("top")).then(|| num("offset", 0.0));
        let fit = fit_toast
            || (layout.is_none()
                && (kind == OverlayKind::Popup
                    || (matches!(kind, OverlayKind::Dialog | OverlayKind::Window)
                        && spec.get("height").is_none())));
        if kind == OverlayKind::Window
            && place.is_none()
            && spec.get("at").is_some_and(|v| v.get("x").is_some())
        {
            place = Some(at);
        }
        let timeout = props.get("timeout").and_then(Value::as_f64).unwrap_or(
            match props.get("level").and_then(Value::as_str) {
                Some("error" | "warning") => 8000.0,
                _ => 5000.0,
            },
        );
        let slot = format!("overlay:{id}");
        // Stacked dialogs return to the exact child. Under the stack, preserve
        // inline mod editors too: falling back to a pane would send drafts to a PTY.
        let mut previous_focus = None;
        if kind.modal_keys() {
            if let Some(top) = self.overlays.iter().rev().find(|o| o.kind.modal_keys()) {
                previous_focus = window.focused(cx).filter(|f| top.focus.contains(f, window));
            } else {
                let path = window.context_stack();
                self.inline_focus = window
                    .focused(cx)
                    .filter(|_| {
                        path.iter().any(|ctx| ctx.contains("Mod"))
                            && path
                                .iter()
                                .any(|ctx| ctx.contains("Input") || ctx.contains("WhistleEditor"))
                    })
                    .map(|f| f.downgrade());
            }
        }
        // The frame takes the keyboard first, so a mod that focuses itself while loading wins.
        let focus = cx.focus_handle();
        if kind.modal_keys() || id == "settings" {
            focus.focus(window, cx);
        }
        if layout.is_none() {
            let copy = self.load_mod_copy(Instance { name, props }, window, cx);
            // Popups (menus) are as tall as what's in them; `height` is the most.
            if fit && let Some(root) = &copy.root {
                root.update(cx, |r, cx| r.set_fit_content(true, cx));
            }
            self.copies.insert(slot.clone(), copy);
        }
        let first_term = layout.as_ref().and_then(|l| {
            l.visible_blocks()
                .into_iter()
                .find(|n| matches!(n.content(), Some(Content::Terminal { .. })))
                .map(|n| n.id.clone())
        });
        let has_layout = layout.is_some();
        self.overlays.push(Overlay {
            id,
            previous_focus,
            kind,
            slot,
            at,
            size,
            expires: (kind == OverlayKind::Toast)
                .then(|| Instant::now() + Duration::from_millis(timeout as u64)),
            focus,
            layout,
            top,
            fit,
            modal: spec.get("modal").and_then(Value::as_bool).unwrap_or(false),
            bare: spec.get("frame").and_then(Value::as_str) == Some("none"),
            place,
            key: key.clone(),
            frame: spec
                .get("mod")
                .and_then(Value::as_str)
                .is_some_and(|m| m.starts_with("frame-")),
        });
        if let Some(k) = &key {
            if spec.get("keep").and_then(Value::as_bool) == Some(true) {
                movable::keep(&self.layout_name, k, &spec);
            } else {
                movable::forget(&self.layout_name, k);
            }
        }
        if kind == OverlayKind::Toast {
            self.toast_scroll.set_offset(Point::default());
        }
        if has_layout {
            self.sync_views(window, cx);
            if kind.modal_keys()
                && let Some(t) = first_term.and_then(|b| self.terms.get(&b))
            {
                t.focus.focus(window, cx);
            }
        } else {
            self.publish_shown_copies();
        }
        cx.notify();
    }

    pub(in crate::window) fn peek_terminal(
        &mut self,
        address: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_overlay("terminal-peek", window, cx);
        let mut children = vec![
            json!({ "type": "block", "size": { "px": 34 }, "content": { "mod": "peek", "props": { "terminal": address } } }),
            json!({ "type": "block", "content": { "terminal": address } }),
        ];
        // The middle block is a live terminal. Mount the mode bar below it
        // without creating a second key handler or covering terminal rows.
        if self.whistle.keyboard.managed()
            && let Some(bar) = self.chrome.find("whistle-bar").filter(|bar| !bar.hidden)
            && let Some(Content::Mod { name, .. }) = bar.content()
            && name == "nix-whistle-ui"
        {
            children.push(json!({
                "type": "block", "size": bar.size, "resizable": false,
                "content": { "mod": name, "props": { "part": "peek" } }
            }));
        }
        self.open_overlay(
            "terminal-peek".into(),
            json!({
                "kind": "dialog", "width": 0.8, "height": 0.8,
                "layout": { "type": "column", "children": children }
            }),
            window,
            cx,
        );
    }

    /// Closes an overlay; a kept window stays closed on the next start too.
    pub(in crate::window) fn close_overlay(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.take_notification_action(id).is_some() {
            cx.dismiss_system_notification(&format!("{}{id}", self.notification_prefix))
                .detach();
            return;
        }
        if let Some(k) = self
            .overlays
            .iter()
            .find(|o| o.id == id)
            .and_then(|o| o.key.clone())
        {
            movable::forget(&self.layout_name, &k);
        }
        self.remove_overlay(id, window, cx);
    }

    pub(in crate::window) fn remove_overlay(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(i) = self.overlays.iter().position(|o| o.id == id) {
            let o = self.overlays.remove(i);
            if self.win_drag.as_ref().is_some_and(|d| d.id == o.id) {
                self.win_drag = None;
            }
            self.bounds.borrow_mut().remove(&o.slot);
            self.remove_copy(&o.slot, window, cx);
            if o.layout.is_some() {
                self.sync_views(window, cx);
            } else {
                self.publish_shown_copies();
            }
            if o.kind.modal_keys() {
                if let Some(top) = self.overlays.iter().rev().find(|o| o.kind.modal_keys()) {
                    if let Some(previous) = o.previous_focus
                        && top.focus.contains(&previous, window)
                        && !top.focus.contains_focused(window, cx)
                    {
                        previous.focus(window, cx);
                    }
                } else if let Some(editor) = self.inline_focus.take().and_then(|f| f.upgrade())
                    && editor.is_rendered(window)
                {
                    // A hidden slot keeps its copy alive, but cannot take the keyboard.
                    editor.focus(window, cx);
                    cx.notify();
                    return;
                }
                self.restore_focus(window, cx);
            }
            cx.notify();
        }
    }
}
