//! The Browser utility edits the initial address and preferences. Only the
//! window knows the parent surface, clipping and overlay lifecycle. Keep all
//! subsequent native input, browser navigation and site data behind it.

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
    #[cfg(target_os = "linux")]
    LinkFailed,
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
        #[cfg(any(target_os = "linux", windows))]
        self.host.close();
        // The same copy can be retained while hidden. Release its editor guard too.
        self.owner.copy.send("native-closed");
    }
}

impl Session {
    #[cfg(target_os = "linux")]
    pub(super) fn shutdown(&self) {
        self.host.shutdown();
    }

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
            .map_or_else(|| "Browser".to_string(), |keys| keys.footer.clone());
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

    pub(super) fn edit_browser(&self, copy: u64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = &self.browser
            && session.owner.copy.id == copy
            && window.is_visible()
            && !self.overlays.iter().any(|o| o.kind != OverlayKind::Toast)
            && self.browser_owner().as_ref() == Some(&session.owner)
        {
            session.host.edit(window, cx);
        }
    }

    #[cfg(target_os = "linux")]
    pub(super) fn launch_browser(
        &mut self,
        copy: Option<u64>,
        choice: Value,
        url: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !window.is_visible() || self.overlays.iter().any(|o| o.kind != OverlayKind::Toast) {
            return;
        }
        let Some(url) = navigation::address(&url, false) else {
            return self.command_error(
                "Browser",
                "Enter an HTTP or HTTPS address without credentials.",
                window,
                cx,
            );
        };

        // A routed web link can reveal Browser, but never silently launch a
        // desktop window or send the address to a mod or remote workspace.
        if copy.is_none() && self.browser_owner().is_none() {
            if self
                .model
                .active_space()
                .is_none_or(|s| s.machine.is_some())
                || !matches!(self.shown_chrome().find("browser").and_then(|n| n.content()),
                     Some(Content::Mod { name, .. }) if name == "nix-browser")
            {
                return self.command_error(
                    "Browser",
                    "Open a local space with the Browser utility first.",
                    window,
                    cx,
                );
            }
            self.run(
                "layout.select",
                serde_json::json!({"stack":"panel-body","child":"browser"}),
                window,
                cx,
            );
            self.run("layout.show", serde_json::json!({"id":"panel"}), window, cx);
        }
        self.sync_browser();
        let Some(owner) = self.browser_owner() else {
            return;
        };
        if copy.is_some_and(|id| id != owner.copy.id) {
            return;
        }
        if let Some(session) = &self.browser {
            session.host.navigate(&url);
            return;
        }
        if choice["browser"] == "webkit" {
            if let Err(message) = self.open_webview(owner, window, cx) {
                self.command_error("Browser", message, window, cx);
            } else if let Some(session) = &self.browser {
                session.host.navigate(&url);
            }
            return;
        }
        // Discovery can invoke XDG tools. Do not block paint, and check
        // the owner again before creating a window for the result.
        let job = cx.background_executor().spawn(async move {
            let fallback = if choice.get("browser").is_none() {
                configured_browser()?
            } else {
                "system"
            };
            crate::workspace::browser::resolve(choice, fallback)
        });
        cx.spawn_in(window, async move |this, cx| {
            let launch = job.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !window.is_visible()
                    || this.browser_owner().as_ref() != Some(&owner)
                    || this.overlays.iter().any(|o| o.kind != OverlayKind::Toast)
                {
                    return;
                }
                if let Some(session) = &this.browser {
                    session.host.navigate(&url);
                    return;
                }
                let (sender, events) = async_channel::unbounded();
                match launch.and_then(|launch| Host::attach(&launch, sender, window)) {
                    Ok(host) => {
                        host.navigate(&url);
                        this.mount_browser(owner, host, events, window, cx);
                    }
                    Err(message) => this.command_error("Browser", message, window, cx),
                }
            });
        })
        .detach();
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
        #[cfg(target_os = "linux")]
        {
            owner.copy.send("focus-address");
            Ok(())
        }
        #[cfg(not(target_os = "linux"))]
        self.open_webview(owner, window, cx)
    }

    fn open_webview(
        &mut self,
        owner: Owner,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let external = configured_browser()?;
        let (sender, events) = async_channel::unbounded();
        let home = crate::workspace::app_dir()
            .canonicalize()
            .map_err(|_| "Cannot resolve the app home.")?;
        let host = Host::new(&home, external, sender, window, cx)?;
        self.mount_browser(owner, host, events, window, cx);
        Ok(())
    }

    fn mount_browser(
        &mut self,
        owner: Owner,
        host: Host,
        events: async_channel::Receiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
                            #[cfg(target_os = "linux")]
                            Event::LinkFailed => this.command_error(
                                "Browser", "Couldn’t open the link in this panel. The previous page is still open.", window, cx,
                            ),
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
