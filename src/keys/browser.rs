//! The Linux WebKit child owns its own keyboard. Pass only the shortcuts
//! for its fixed toolbar actions, never personal commands or editor content.
use super::Listing;
use super::client::{Client, stroke};
use super::dialog::{Dialog, safe_in_text};
use gpui::OperatingSystem;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const DEFAULTS: &[(&str, &str)] = &[
    ("address", "ctrl-l"),
    ("reload", "ctrl-r"),
    ("search", "ctrl-f"),
    ("back", "alt-left"),
    ("forward", "alt-right"),
    ("close", "ctrl-w"),
];

pub(crate) struct BrowserKeys {
    pub(crate) message: String,
    pub(crate) footer: String,
}
impl gpui::Global for BrowserKeys {}

impl BrowserKeys {
    pub(super) fn compile(
        client: &Client,
        dialog: &Dialog,
        listing: &mut Listing,
        managed: bool,
    ) -> Result<Self, String> {
        let os = OperatingSystem::Linux;
        for action in client.browser.keys() {
            if !DEFAULTS.iter().any(|(name, _)| *name == action.as_str()) {
                return Err(format!("unknown action browser.{action}"));
            }
        }
        let mut keys = Vec::<(&str, Vec<String>)>::new();
        // Follow the effective entry, including a personal keys.json binding
        // or the spare Ctrl+Shift+Space. GTK has no multi-stroke bindings.
        let mut entry: Vec<String> = listing
            .iter()
            .filter_map(|(section, key, action)| {
                if !matches!(
                    section.as_str(),
                    "global" | "layout:main" | "mod:nix-whistle"
                ) || !matches!(
                    action.as_str(),
                    "nix-whistle.mode:whistle" | "nix-whistle.switch-mode"
                ) || !stroke(key, os).is_ok_and(|s| safe_in_text(&s))
                {
                    return None;
                }
                Some(key.clone())
            })
            .collect();
        if !managed && entry.is_empty() {
            entry.push("ctrl-space".into());
        }
        keys.push(("leave", entry));
        keys.push(("cancel", dialog.aliases["cancel"].clone()));
        let inputs = client.widgets.get("input");
        for (name, default) in [("submit", "enter"), ("shift-submit", "shift-enter")] {
            keys.push((
                name,
                inputs
                    .and_then(|k| k.get(name))
                    .cloned()
                    .unwrap_or_else(|| vec![default.into()]),
            ));
        }
        for &(name, default) in DEFAULTS {
            keys.push((
                name,
                client
                    .browser
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| vec![default.into()]),
            ));
        }

        // Send structured keys. The child maps a closed set of actions to
        // callbacks and receives no arbitrary command names or arguments.
        let mut payload = BTreeMap::<String, Vec<Value>>::new();
        let mut assigned = BTreeMap::<String, String>::new();
        let mut labels = Vec::new();
        for (name, aliases) in keys {
            let group = payload.entry(name.into()).or_default();
            let path = match name {
                "leave" => "desktop.whistle".into(),
                "cancel" => "dialog.cancel".into(),
                "submit" | "shift-submit" => format!("widgets.input.{name}"),
                _ => format!("browser.{name}"),
            };
            for key in aliases {
                let parsed = stroke(&key, os).map_err(|error| format!("{path}: {error}"))?;
                if parsed.modifiers.function {
                    if path.starts_with("browser.") {
                        return Err(format!(
                            "{path}: the Linux toolbar cannot match the Fn modifier"
                        ));
                    }
                    // GTK has no Fn mask. Never drop it from an inherited
                    // chord and capture a different shortcut instead.
                    continue;
                }
                if !safe_in_text(&parsed) {
                    return Err(format!("{path} would intercept text input on {key:?}"));
                }
                let normalized = parsed.unparse(os);
                if let Some(other) = assigned.get(&normalized) {
                    // Inherited entry and editor keys take priority. A
                    // personal keys.json must not invalidate Desktop keys.
                    if !other.starts_with("browser.") {
                        continue;
                    }
                    return Err(format!(
                        "{key} is assigned to both {other} and {path} in Browser"
                    ));
                }
                assigned.insert(normalized, path.clone());
                let label = super::shortcut_label(&key)
                    .replace('⇧', "Shift")
                    .replace(' ', "+")
                    .replace("Page+Up", "Page Up")
                    .replace("Page+Down", "Page Down");
                if name == "leave" {
                    labels.push(label.clone());
                }
                let mods = parsed.modifiers;
                group.push(json!({
                    "key": parsed.key,
                    "ctrl": mods.control,
                    "alt": mods.alt,
                    "shift": mods.shift,
                    "super": mods.platform,
                    "label": label,
                }));
                listing.push(("browser".into(), key, format!("browser.{name}")));
            }
        }
        let footer = labels.first().map_or_else(
            || "Herdr profile".into(),
            |key| format!("Herdr profile · {key} to leave"),
        );
        Ok(Self {
            message: format!("keys {}\n", serde_json::to_string(&payload).unwrap()),
            footer,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn compile(text: &str, listing: &mut Listing) -> Result<BrowserKeys, String> {
        let os = OperatingSystem::Linux;
        let client = Client::parse(Some(text), os)?;
        let dialog = Dialog::compile(&client.dialog, os, client.widgets.get("input"))?;
        BrowserKeys::compile(&client, &dialog, listing, true)
    }

    fn shortcuts(text: &str) -> Value {
        let mut listing = vec![
            (
                "layout:main".into(),
                "ctrl-g".into(),
                "nix-whistle.mode:whistle".into(),
            ),
            ("global".into(), "ctrl-1".into(), "send:personal".into()),
        ];
        let keys = compile(text, &mut listing).unwrap();
        assert_eq!(keys.footer, "Herdr profile · Ctrl+G to leave");
        assert!(!keys.message.contains("personal"));
        assert!(!keys.message.contains("ctrl-1"));
        assert_eq!(keys.message.lines().count(), 1);
        serde_json::from_str(keys.message.strip_prefix("keys ").unwrap()).unwrap()
    }

    #[test]
    fn default_browser_actions_match_the_linux_reference() {
        let reference: Value =
            serde_json::from_str(include_str!("../../docs/keybindings.json")).unwrap();
        let defaults: BTreeMap<_, _> = DEFAULTS.iter().map(|(name, key)| (*name, [*key])).collect();
        assert_eq!(reference["browser"], json!(defaults));
        assert_eq!(shortcuts("{}"), shortcuts(&reference.to_string()));
    }

    #[test]
    fn only_toolbar_bindings_and_effective_desktop_entries_cross_the_pipe() {
        let keys = shortcuts(
            r#"{"browser":{"search":["f7","ctrl-shift-s"],"close":[],"back":["ctrl-g"]},"dialog":{"cancel":["f5"]},"widgets":{"input":{"submit":["f9"]}}}"#,
        );
        assert_eq!(keys["search"][0]["key"], "f7");
        assert_eq!(keys["search"][1]["ctrl"], true);
        assert_eq!(keys["search"][1]["shift"], true);
        assert_eq!(keys["leave"][0]["label"], "Ctrl+G");
        assert_eq!(keys["cancel"][0]["key"], "f5");
        assert_eq!(keys["submit"][0]["key"], "f9");
        assert_eq!(keys["back"], json!([]));
        assert_eq!(keys["close"], json!([]));
    }

    #[test]
    fn reject_unknown_ambiguous_and_text_stealing_browser_keys() {
        for text in [
            r#"{"browser":{"execute":["ctrl-e"]}}"#,
            r#"{"browser":{"back":["ctrl-f"]}}"#,
            r#"{"browser":{"address":["a"]}}"#,
            r#"{"browser":{"forward":["g g"]}}"#,
            r#"{"browser":{"reload":["fn-f4"]}}"#,
        ] {
            assert!(compile(text, &mut Vec::new()).is_err(), "{text}");
        }
    }
}
