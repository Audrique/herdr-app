//! The Browser utility owns the mode picker and the legacy previews. Only the
//! window knows the real parent surface, clipping and overlay lifecycle. Keep
//! the native address bar, page and profile entirely behind that boundary.

#[cfg(any(target_os = "linux", windows, test))]
mod navigation;
#[cfg(windows)]
pub(crate) mod webview2;

use crate::layout::Content;
use crate::mods;
use crate::window::{AppWindow, OverlayKind, workspace_file};
use crate::workspace::settings;
use gpui::*;
use serde_json::Value;

#[cfg(any(target_os = "linux", windows))]
mod child;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "linux", windows))]
use child::Host;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::Host;

/// Exhaustive on purpose. No page-controlled strings cross into the app.
enum Event {
    Focus(bool),
    Close,
    #[cfg(target_os = "macos")]
    Release,
    #[cfg(any(target_os = "linux", windows))]
    Failed(&'static str),
}

#[derive(PartialEq)]
struct Owner {
    layout: String,
    space: String,
    copy: mods::CopyHandle,
}

pub(super) struct Session {
    owner: Owner,
    host: Host,
    _events: Task<()>,
}

impl Drop for Session {
    fn drop(&mut self) {
        // The same copy can be retained while hidden. Release its editor guard too.
        self.owner.copy.send("native-closed");
    }
}

impl Session {
    #[cfg(target_os = "linux")]
    pub(super) fn sync_keys(&self, cx: &App) {
        self.host.set_keys(cx);
    }

    #[cfg(any(target_os = "linux", windows))]
    pub(super) fn return_keyboard(&self) {
        self.host.blur();
    }

    pub(super) fn render(&self, app: &AppWindow, cx: &mut Context<AppWindow>) -> AnyElement {
        #[cfg(target_os = "linux")]
        let footer = cx
            .try_global::<crate::keys::browser::BrowserKeys>()
            .map_or_else(|| "Herdr profile".to_string(), |keys| keys.footer.clone());
        #[cfg(not(target_os = "linux"))]
        let footer = "Herdr profile · Ctrl+Space to leave";
        let covered = app.overlays.iter().any(|o| o.kind != OverlayKind::Toast);
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(settings::color_or_literal("background"))
            .child(
                div()
                    .flex_1()
                    .relative()
                    .min_h_0()
                    .child(self.host.surface(covered)),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(settings::z(30.))
                    .px(settings::z(8.))
                    .text_size(settings::z(11.))
                    .text_color(settings::color_or_literal("muted"))
                    .border_t_1()
                    .border_color(settings::color_or_literal("border"))
                    .child(div().min_w_0().truncate().child(footer))
                    .child(
                        div()
                            .id("browser-done")
                            .flex_none()
                            .cursor_pointer()
                            .px(settings::z(8.))
                            .py(settings::z(3.))
                            .rounded(settings::z(5.))
                            .text_color(settings::color_or_literal("foreground"))
                            .hover(|style| style.bg(settings::color_or_literal("hover")))
                            .on_click(cx.listener(|app, _, window, cx| {
                                app.close_browser(window, cx);
                            }))
                            .child("Done"),
                    ),
            )
            .into_any_element()
    }
}

impl AppWindow {
    fn browser_owner(&self) -> Option<Owner> {
        let space = self.model.active_space()?;
        let copy = self.copies.get("browser")?;
        let handle = copy.shown()?;
        if space.machine.is_some() || copy.inst.name != "nix-browser" {
            return None;
        }
        self.shown_chrome()
            .visible_blocks()
            .iter()
            .any(|n| n.id == "browser"
                && matches!(n.content(), Some(Content::Mod { name, .. }) if name == "nix-browser"))
            .then(|| Owner {
                layout: self.layout_name.clone(),
                space: space.id.clone(),
                copy:handle.clone(),
            })
    }

    pub(super) fn sync_browser(&mut self) {
        if let Some(session) = &self.browser
            && self.browser_owner().as_ref() != Some(&session.owner)
        {
            self.browser = None;
        }
    }

    fn close_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.browser = None;
        self.restore_focus(window, cx);
        cx.notify();
    }

    #[cfg(target_os = "linux")]
    pub(super) fn launch_browser(
        &self,
        copy: Option<u64>,
        choice: Value,
        url: String,
        window: &Window,
    ) {
        // A utility activation can arrive after switching spaces or layouts.
        // Ordinary web links do not need a mounted copy.
        if let Some(id) = copy
            && (!window.is_visible()
                || self.browser.is_some()
                || self.overlays.iter().any(|o| o.kind != OverlayKind::Toast)
                || self.browser_owner().is_none_or(|owner| owner.copy.id != id))
        {
            return;
        }
        let sender = self.host.sender();
        let id = mods::new_overlay_id();
        // Browser discovery, profile checks and reaping stay off the UI thread.
        std::thread::spawn(move || {
            let result = (|| {
                if !(url.is_empty() && copy.is_some()) && navigation::address(&url, false).is_none()
                {
                    return Err("Enter an HTTP or HTTPS address without credentials.");
                }
                let fallback = if choice.get("browser").is_none() {
                    configured_browser()?
                } else {
                    "system"
                };
                let mut child = crate::workspace::browser::start(choice, &url, fallback)?;
                if child.wait().is_ok_and(|status| status.success()) {
                    Ok(())
                } else {
                    Err("Browser exited with an error. Check the selected profile.")
                }
            })();
            if let Err(message) = result {
                let _ = sender.try_send(mods::Request::OpenOverlay {
                    id,
                    spec: serde_json::json!({"kind":"toast","notification":{"title":"Couldn’t open browser","body":message,"level":"error"}}),
                });
            }
        });
    }

    pub(super) fn open_browser(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        self.sync_browser();
        let owner = self
            .browser_owner()
            .ok_or("Open Browser in a local space first.")?;
        if !window.is_visible() || self.overlays.iter().any(|o| o.kind != OverlayKind::Toast) {
            return Err("Return to the Browser panel first.");
        }
        if let Some(session) = &self.browser {
            session.host.focus(window, cx);
            return Ok(());
        }
        let external = configured_browser()?;
        let (sender, events) = async_channel::unbounded();
        let home = crate::workspace::app_dir()
            .canonicalize()
            .map_err(|_| "Cannot resolve the app home.")?;
        let host = Host::new(&home, external, sender, window, cx)?;
        #[cfg(target_os = "linux")]
        host.set_keys(cx);
        owner.copy.send("native-shown");
        let task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update_in(cx, |this, window, cx| {
                        let Some(session) = &this.browser else { return };
                        match event {
                            Event::Focus(focus) => {
                                session.owner.copy.send(if focus {
                                    "native-focus"
                                } else {
                                    "native-blur"
                                });
                            }
                            Event::Close => this.close_browser(window, cx),
                            #[cfg(target_os = "macos")]
                            Event::Release => this.restore_focus(window, cx),
                            #[cfg(any(target_os = "linux", windows))]
                            Event::Failed(reason) => {
                                this.close_browser(window, cx);
                                this.command_error("Browser", reason, window, cx);
                            }
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        self.browser = Some(Session {
            owner,
            host,
            _events: task,
        });
        cx.notify();
        Ok(())
    }
}

fn configured_browser() -> Result<&'static str, &'static str> {
    let settings = crate::workspace::text::read(&workspace_file("settings.json"))
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or(Value::Null);
    external_browser(&settings)
}

/// A selector, never a command template or arbitrary executable arguments.
fn external_browser(settings: &Value) -> Result<&'static str, &'static str> {
    let name = match settings.get("browser_external") {
        None => "system",
        Some(Value::String(name)) => name.as_str(),
        Some(_) => return Err("Choose a supported browser_external in settings.json."),
    };
    [
        "system", "chrome", "chromium", "firefox", "brave", "edge", "safari",
    ]
    .into_iter()
    .find(|&v| v == name && (v != "safari" || cfg!(target_os = "macos")))
    .ok_or("Choose a supported browser_external in settings.json.")
}

#[cfg(test)]
mod tests {
    use super::external_browser;
    use serde_json::json;

    #[test]
    fn external_selection_is_independent_of_debugging_and_never_takes_arguments() {
        assert_eq!(
            external_browser(&json!({"browser_use_chrome":true})),
            Ok("system")
        );
        assert_eq!(
            external_browser(&json!({"browser_external":"chrome"})),
            Ok("chrome")
        );
        assert!(external_browser(&json!({"browser_external":["firefox"]})).is_err());
        for value in [
            "",
            "chrome --no-sandbox",
            "/bin/sh",
            "firefox; echo",
            "file:///",
        ] {
            assert!(external_browser(&json!({"browser_external":value})).is_err());
        }
    }
}
