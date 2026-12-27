use crate::window::AppWindow;
use crate::workspace::settings;
use crate::{model, mods};
use gpui::*;
use serde_json::{Value, json};

/// A system notification click brings Herdr forward and runs its action or
/// reaches the mod that posted it. Install this before opening a window so
/// a click that started Herdr can still reach the mod.
pub fn follow_notification_clicks(cx: &mut App) {
    cx.on_system_notification_response(|response, cx| {
        cx.activate(true);
        if let Some(main) = cx
            .windows()
            .into_iter()
            .find_map(|w| w.downcast::<AppWindow>())
        {
            let _ = main.update(cx, |this, window, cx| {
                window.activate_window();
                if let Some(id) = response.tag.strip_prefix(&this.notification_prefix)
                    && let Some(action) = this.take_notification_action(id)
                {
                    cx.dismiss_system_notification(&response.tag).detach();
                    if let Some(name) = action["name"].as_str() {
                        this.run(name, action["args"].clone(), window, cx);
                    }
                }
            });
        }
        crate::platform::notifications::clicked(&response.tag);
    });
}

impl AppWindow {
    /// Plays the attention sound and, unless the person is looking at that agent,
    /// posts a notification they can click to go there.
    pub(in crate::window) fn alert(
        &mut self,
        addr: &str,
        alert: model::Alert,
        looking: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sounds = &settings::get().sounds;
        if sounds.enabled {
            sounds.play(if alert == model::Alert::Blocked {
                "blocked"
            } else {
                "done"
            });
        }
        let Some((space, tab, _)) = self.model.terminal_location(addr) else {
            return;
        };
        let place = (!looking).then(|| {
            format!(
                "{} / {}",
                self.model.space_name(space, &crate::window::home()),
                space.tab_name(tab)
            )
        });
        let tab = tab.id.clone();
        if self.model.unsettle(&tab) {
            self.save_layout_changes();
            self.publish_snapshot(cx);
        }
        if looking {
            return;
        }
        let rec = self.inventory.live.get(addr);
        let app = self.model.agent(addr).and_then(|a| a.app.as_deref());
        let name = rec
            .and_then(|r| {
                r.get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            })
            .or_else(|| app.map(crate::workspace::programs::name))
            .unwrap_or_else(|| "An agent".into());
        let (title, level) = match alert {
            model::Alert::Blocked => (format!("{name} needs you"), "error"),
            model::Alert::Done => (format!("{name} finished"), "info"),
        };
        let notification = json!({
            "title": title, "body": place, "level": level,
            "action": { "name": "agent.focus", "args": { "terminal": addr } },
        });
        self.open_overlay(
            mods::new_overlay_id(),
            json!({ "kind": "toast", "notification": notification }),
            window,
            cx,
        );
    }

    pub(in crate::window) fn take_notification_action(&mut self, id: &str) -> Option<Value> {
        let index = self
            .notification_actions
            .iter()
            .position(|(key, _)| key == id)?;
        self.notification_actions
            .remove(index)
            .map(|(_, action)| action)
    }
}
