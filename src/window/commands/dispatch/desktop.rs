use super::Update;

use crate::window::AppWindow;
use crate::window::views::overlays::mod_overlay;
use crate::workspace::settings;
use gpui::*;
use serde_json::{Value, json};

impl AppWindow {
    pub(super) fn desktop_command(
        &mut self,
        name: &str,
        args: &Value,
        person: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Update, String> {
        match name {
            "app.history" | "app.recently_closed" => {
                self.show_history(name == "app.recently_closed", window, cx);
                return Ok(Update::Handled);
            }
            "app.reopen" | "app.forget_closed" => {
                if !person {
                    return Err("Use Recently Closed interactively".into());
                }
                self.closed_action(name, args, window, cx)?;
                return Ok(Update::Handled);
            }
            "app.undo" => {
                if !person {
                    return Err("Use Recent actions to undo interactively".into());
                }
                self.undo_action(args, window, cx)?;
            }
            "mod.clone" => {
                let name = Self::text_arg(args, "name").unwrap_or_default();
                let to = Self::string_arg(args, "as").unwrap_or_else(|| format!("{name}-copy"));
                if let Err(e) = crate::workspace::clone_mod(name, &to) {
                    return Err(format!("cannot clone mod: {e}"));
                }
                self.sync_folders(window, cx);
            }
            "mod.open" => {
                let name = Self::text_arg(args, "name").unwrap_or_default();
                let Some(f) = self.view_mod(name) else {
                    return Err(format!("no mod folder {name:?}"));
                };
                let mut spec = mod_overlay(&f.dir);
                spec["mod"] = json!(name);
                // One popup per mod: running mod.open again toggles it, like app.settings.
                let id = format!("mod-{name}");
                if self.overlays.iter().any(|o| o.id == id) {
                    self.close_overlay(&id, window, cx);
                } else {
                    self.open_overlay(id, spec, window, cx);
                }
            }
            "overlay.close" => {
                let id = Self::string_arg(args, "id").or_else(|| {
                    self.overlays
                        .iter()
                        .rev()
                        .find(|o| o.kind.modal_keys())
                        .map(|o| o.id.clone())
                });
                if let Some(id) = id {
                    self.close_overlay(&id, window, cx);
                }
                return Ok(Update::Handled);
            }
            "app.welcome" => {
                self.open_welcome(window, cx);
                return Ok(Update::Handled);
            }
            "app.settings" => {
                let section = Self::string_arg(args, "section");
                if self.overlays.iter().any(|o| o.id == "settings") {
                    self.raise_window("settings", cx);
                    if let Some(target) =
                        self.copies.get("overlay:settings").and_then(|c| c.shown())
                    {
                        let command = section
                            .map_or_else(|| "focus".into(), |section| format!("section:{section}"));
                        target.send(&command);
                    }
                } else {
                    let width = (f32::from(window.viewport_size().width) / settings::zoom() - 24.0)
                        .clamp(1.0, 920.0);
                    let spec = json!({ "mod": "frame-settings", "kind": "window", "key": "settings", "frame": true,
                    "width": width, "props": { "section": section } });
                    self.open_overlay("settings".into(), spec, window, cx);
                }
                return Ok(Update::Handled);
            }
            "app.test_notification" => {
                cx.show_system_notification(crate::platform::notifications::test_notification())
            }
            "app.help" => {
                if self.overlays.iter().any(|o| o.id == "help") {
                    self.close_overlay("help", window, cx);
                } else {
                    let spec =
                        json!({ "mod": "help", "kind": "dialog", "width": 640, "height": 520 });
                    self.open_overlay("help".into(), spec, window, cx);
                }
                return Ok(Update::Handled);
            }
            "app.reset" => self.reset_configuration(window, cx)?,
            "app.quit" => cx.quit(),
            "app.restart" => {
                if !crate::platform::spawn::relaunch() {
                    return Err("cannot restart Herdr. Close and reopen it to switch.".into());
                }
                self.drain_documents(window, cx);
                cx.quit();
            }
            "window.close" | "window.minimize" | "window.maximize" => {
                self.window_command(name, window, cx);
                return Ok(Update::Handled);
            }
            // Hiding apps is macOS's (bound natively there).
            "app.hide" | "app.hide_others" | "app.show_all" => return Ok(Update::Handled),
            _ => return Err(format!("unhandled command {name:?}")),
        }
        Ok(Update::Sync)
    }
}
