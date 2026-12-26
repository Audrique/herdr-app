import type { Theme } from "../../../frontend.js";
import type { SettingsUI } from "../ui.js";
import { isObject } from "../shared/json.js";
import { div } from "gpui-kit";
import { v_flex } from "gpui-base";
import { MONO } from "../ui.js";
import { playSound, run, window } from "herdr";

function file(value: unknown) {
  if (typeof value !== "string" || !value) {
    return "Herdr's sound";
  }
  return div()
    .font_family(MONO)
    .child(value.split(/[\\/]/).at(-1) ?? value);
}

export function alerts(ui: SettingsUI, t: Theme) {
  const { person } = ui.store;
  const sounds = isObject(person.sounds) ? person.sounds : {};
  const on = sounds.enabled !== false;
  return v_flex()
    .w_full()
    .gap(26)
    .child(
      ui.group(
        t,
        "Sounds",
        [
          ui.row(
            t,
            "Play sounds",
            "When an agent needs you, and when one finishes while you're not looking.",
            ui.toggle(t, "st-sounds", on, (_e, cx) =>
              ui.store.change(
                (p) => {
                  if (p.sounds !== undefined && p.sounds !== null && !isObject(p.sounds)) {
                    throw new Error("sounds must be an object");
                  }
                  p.sounds = { ...p.sounds, enabled: p.sounds?.enabled === false };
                },
                cx,
                "sounds",
              ),
            ),
            "sounds",
          ),
          ui.row(
            t,
            "An agent needs you",
            file(sounds.blocked),
            ui.button(t, "st-play-blocked", "Play", () => playSound("blocked")),
          ),
          ui.row(
            t,
            "An agent finished",
            file(sounds.done),
            ui.button(t, "st-play-done", "Play", () => playSound("done")),
          ),
        ],
        "Want your own sounds? Ask your agent to set sounds.done and sounds.blocked in settings.json to an MP3.",
      ),
    )
    .child(
      ui.group(t, "Notifications", [
        ui.row(
          t,
          "Show notifications",
          "Choose where Herdr shows app and agent alerts.",
          ui.segmented(
            t,
            "st-notifications",
            [
              ["in_app", "In-app"],
              ["system", "System"],
            ],
            person.notifications === "system" ? "system" : "in_app",
            (value, cx) =>
              ui.store.change(
                (p) => {
                  if (value === "in_app") {
                    delete p.notifications;
                  } else {
                    p.notifications = value;
                  }
                },
                cx,
                "notifications",
              ),
          ),
          "notifications",
        ),
        ui.row(
          t,
          "Send a test notification",
          window()?.platform === "macos"
            ? "macOS may ask for permission the first time."
            : "See how a notification shows outside Herdr.",
          ui.button(t, "st-test-notification", "Send", () => run("app.test_notification")),
        ),
      ]),
    );
}
