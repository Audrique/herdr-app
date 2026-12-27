//! Native shortcuts run before a mod sees the keystroke. Keep their named
//! aliases beside the Whistle bindings without modifying a personal keys.json.
use super::bindings::{Binding, Sections, defaults};
use gpui::{Keystroke, OperatingSystem};
use std::collections::BTreeMap;

pub(super) type Aliases = BTreeMap<String, Vec<String>>;
pub(super) type Widgets = BTreeMap<String, Aliases>;

#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub(super) struct Client {
    #[cfg(target_os = "linux")]
    movement: serde_json::Value,
    desktop: Aliases,
    terminal: Aliases,
    pub(super) dialog: Aliases,
    #[cfg(target_os = "linux")]
    pub(super) browser: Aliases,
    pub(super) widgets: Widgets,
}

const TERMINAL: &[(&str, &str)] = &[
    ("copy", "terminal.copy"),
    ("paste", "terminal.paste"),
    ("paste-image", "terminal.paste_image"),
    ("search", "terminal.search"),
    ("select-all", "terminal.select_all"),
    ("word-left", "send:\x1bb"),
    ("word-right", "send:\x1bf"),
    ("delete-word", "send:\x17"),
    ("line-start", "send:\x01"),
    ("line-end", "send:\x05"),
    ("delete-to-start", "send:\x15"),
];

const DESKTOP: &[(&str, &str, &str, &str)] = &[
    ("undo", "mod:nix-whistle", "app.undo", "ctrl-z"),
    ("history", "mod:nix-whistle", "app.history", "ctrl-shift-z"),
    // Choose the optional entry fallback after applying explicit aliases.
    (
        "whistle",
        "layout:main",
        "nix-whistle.mode:whistle",
        "ctrl-space",
    ),
];

pub(super) fn same(a: &Keystroke, b: &Keystroke) -> bool {
    a.key == b.key && a.modifiers == b.modifiers
}

pub(super) fn stroke(key: &str, os: OperatingSystem) -> Result<Keystroke, String> {
    let stroke = Keystroke::parse_with_os(key, os).map_err(|e| e.to_string())?;
    let name = stroke.key.as_str();
    let function_key = name
        .strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=24).contains(&n));
    if key.contains(char::is_whitespace)
        || key.ends_with('-') && key != "-" && !key.ends_with("--")
        || stroke.key_char.is_some()
        || !(name.chars().count() == 1
            || function_key
            || matches!(
                name,
                "space"
                    | "tab"
                    | "escape"
                    | "enter"
                    | "backspace"
                    | "delete"
                    | "insert"
                    | "home"
                    | "end"
                    | "pageup"
                    | "pagedown"
                    | "up"
                    | "down"
                    | "left"
                    | "right"
            ))
    {
        return Err(format!("invalid single keystroke {key:?}"));
    }
    Ok(stroke)
}

fn shipped_terminal(shipped: &Sections, action: &str) -> Vec<String> {
    shipped["terminal"]
        .iter()
        .filter(|(_, value)| matches!(value, Binding::String(a) if a == action))
        .map(|(key, _)| key.clone())
        .collect()
}

// A chord's first stroke is occupied too. Respect explicit keys.json
// choices, including aliases like secondary and actions set to terminal.
fn free(sections: &Sections, stroke: &Keystroke, os: OperatingSystem) -> bool {
    ["global", "layout:main", "terminal", "mod:nix-whistle"]
        .iter()
        .filter_map(|s| sections.get(*s))
        .flat_map(|keys| keys.keys())
        .filter_map(|key| Keystroke::parse_with_os(key.split_whitespace().next()?, os).ok())
        .all(|other| !same(stroke, &other))
}

impl Client {
    pub(super) fn parse(text: Option<&str>, os: OperatingSystem) -> Result<Self, String> {
        let Some(text) = text else {
            return Ok(Self::default());
        };
        let json: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if !json.is_object() {
            return Err("expected an object".into());
        }
        let client: Self = serde_json::from_value(json).map_err(|e| e.to_string())?;
        let mut desktop = client.desktop.clone();
        let mut terminal = client.terminal.clone();
        for &(name, _, _, key) in DESKTOP {
            desktop
                .entry(name.into())
                .or_insert_with(|| vec![key.into()]);
        }
        let shipped = defaults();
        for &(name, action) in TERMINAL {
            terminal
                .entry(name.into())
                .or_insert_with(|| shipped_terminal(&shipped, action));
        }
        let mut assigned = Vec::<(Keystroke, String)>::new();
        for (section, actions) in [("desktop", &desktop), ("terminal", &terminal)] {
            for (name, keys) in actions {
                let known = if section == "desktop" {
                    DESKTOP.iter().any(|entry| entry.0 == name)
                } else {
                    TERMINAL.iter().any(|entry| entry.0 == name)
                };
                if !known {
                    return Err(format!("unknown action {section}.{name}"));
                }
                for key in keys {
                    let path = format!("{section}.{name}");
                    let stroke = stroke(key, os).map_err(|e| format!("{path}: {e}"))?;
                    if let Some((_, other)) = assigned.iter().find(|(k, _)| same(k, &stroke)) {
                        return Err(format!("{key} is assigned to both {other} and {path}"));
                    }
                    assigned.push((stroke, path));
                }
            }
        }
        Ok(client)
    }

    // Native shortcuts run before Whistle, even with Normal active on a
    // terminal. Check the actual first strokes, including personal chords
    // and the optional entry fallback. Never put a personal command in an error.
    #[cfg(target_os = "linux")]
    pub(super) fn typing_conflict(&self, native: &[(String, String, String)]) -> Option<String> {
        let os = OperatingSystem::Linux;
        let aliases: Vec<_> = match self.movement["type"].as_array() {
            Some(keys) => keys.iter().filter_map(serde_json::Value::as_str).collect(),
            None => vec!["i"],
        };
        let typing: Vec<_> = aliases
            .into_iter()
            .filter_map(|key| stroke(key, os).ok())
            .collect();
        for (section, keys, action) in native {
            if !matches!(
                section.as_str(),
                "global" | "layout:main" | "terminal" | "mod:nix-whistle"
            ) || matches!(
                action.as_str(),
                "terminal" | "nix-whistle.mode:type" | "nix-whistle.switch-mode"
            ) {
                continue;
            }
            let Some(first) = keys
                .split_whitespace()
                .next()
                .and_then(|key| stroke(key, os).ok())
            else {
                continue;
            };
            if typing.iter().any(|key| same(key, &first)) {
                let owner = DESKTOP
                    .iter()
                    .find(|(_, scope, command, _)| *scope == section && *command == action)
                    .map(|(name, ..)| format!("desktop.{name}"))
                    .or_else(|| {
                        TERMINAL
                            .iter()
                            .find(|(_, command)| section == "terminal" && *command == action)
                            .map(|(name, _)| format!("terminal.{name}"))
                    })
                    .unwrap_or_else(|| format!("A {section} shortcut from keys.json"));
                return Some(format!(
                    "{owner} would block movement.type. Choose different keys"
                ));
            }
        }
        None
    }

    pub(super) fn apply(
        &self,
        mut sections: Sections,
        whistle: bool,
        os: OperatingSystem,
    ) -> Sections {
        if !self.terminal.is_empty() {
            self.terminal_keys(&mut sections, os);
        }
        if whistle {
            for &(name, section, action, default) in DESKTOP {
                let keys = self.desktop.get(name);
                let use_default = keys.is_none_or(|keys| keys.len() == 1 && keys[0] == default);
                let aliases = if use_default && name == "whistle" {
                    vec![default, "ctrl-shift-space"]
                } else if let Some(keys) = keys {
                    keys.iter().map(String::as_str).collect()
                } else {
                    vec![default]
                };
                for key in aliases {
                    let stroke = Keystroke::parse_with_os(key, os).expect("validated native key");
                    if free(&sections, &stroke, os) {
                        sections
                            .entry(section.into())
                            .or_default()
                            .insert(key.into(), Binding::String(action.into()));
                        if use_default {
                            break;
                        }
                    }
                }
            }
        }
        sections
    }

    fn terminal_keys(&self, sections: &mut Sections, os: OperatingSystem) {
        let shipped = defaults();
        let mut add = Vec::new();
        for &(name, action) in TERMINAL {
            let Some(keys) = self.terminal.get(name) else {
                continue;
            };
            let original = shipped_terminal(&shipped, action);
            // A complete reference file with unchanged values must not
            // reinstate shortcuts someone removed from their keys.json.
            if original.len() == keys.len() && original.iter().all(|key| keys.contains(key)) {
                continue;
            }
            if let Some(existing) = sections.get_mut("terminal") {
                for key in original {
                    if matches!(existing.get(&key), Some(Binding::String(a)) if a == action) {
                        existing.remove(&key);
                    }
                }
            }
            add.extend(keys.iter().map(|key| (key, action)));
        }
        // Remove all displaced defaults before adding any alias so a swap
        // does not depend on the order of the file.
        for (key, action) in add {
            let stroke = Keystroke::parse_with_os(key, os).expect("validated native key");
            if free(sections, &stroke, os) {
                sections
                    .entry("terminal".into())
                    .or_default()
                    .insert(key.clone(), Binding::String(action.into()));
            }
        }
    }
}

#[cfg(test)]
mod tests;
