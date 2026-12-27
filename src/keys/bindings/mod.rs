//! Resolve personal key sections and compile GPUI actions against the command catalog.
//! String actions can send literal text, give a key back to the terminal,
//! invoke a command with its first argument or deliver a mod command.
//! Object actions pass typed, named arguments to the command catalog.
mod file;
mod labels;
#[cfg(test)]
mod tests;

use super::Listing;
pub use file::DEFAULTS;
pub use file::path;
use gpui::{App, KeyBinding, KeyBindingContextPredicate, NoAction};
use herdr_shell::action::ShellAction;
pub use labels::shortcut_label;
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(serde::Deserialize)]
#[serde(untagged)]
pub(super) enum Binding {
    String(String),
    Object(serde_json::Map<String, serde_json::Value>),
}

pub(super) type Sections = BTreeMap<String, BTreeMap<String, Binding>>;

/// Kept separate from string actions so colon payloads always stay literal.
#[derive(Clone, PartialEq, gpui::Action, serde::Deserialize)]
#[action(no_json)]
pub struct CommandBinding {
    command: Result<(String, serde_json::Value), String>,
}

impl CommandBinding {
    pub fn command(&self) -> Result<(String, serde_json::Value), String> {
        self.command.clone()
    }

    // Invalid objects stay bound so the shortcut can show its own error toast.
    fn parse(
        value: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<(String, serde_json::Value), String> {
        use serde_json::{Value, json};
        if let Some(key) = value
            .keys()
            .find(|k| !matches!(k.as_str(), "command" | "args"))
        {
            return Err(format!(
                "unknown key binding field {key:?}; use command and args"
            ));
        }
        let name = value
            .get("command")
            .and_then(Value::as_str)
            .ok_or("key binding command must be a string")?;
        let name = saved_action(name);
        let command = crate::commands::find(&name)
            .ok_or_else(|| format!("unknown key binding command {name:?}"))?;
        let args = value.get("args").cloned().unwrap_or_else(|| json!({}));
        if !args.is_object() {
            return Err(format!("{name}: key binding args must be an object"));
        }
        crate::commands::validate_args(command, &args)?;
        Ok((name, args))
    }
}

pub(super) fn defaults() -> Sections {
    serde_json::from_str(DEFAULTS).expect("defaults/keys.json is valid")
}

pub(super) use file::read;

pub(super) fn decode(text: &str) -> Result<Sections, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

pub(super) fn compile(sections: Sections, cx: &App) -> Result<(Vec<KeyBinding>, Listing), String> {
    let sections = installed(sections);
    let native = bindings(&sections, cx)?;
    Ok((native, describe(sections)))
}

pub(super) fn default_listing() -> Listing {
    describe(installed(defaults()))
}

fn describe(sections: Sections) -> Listing {
    let mut out = Vec::new();
    for (s, keys) in sections {
        for (k, a) in keys {
            match a {
                Binding::String(a) => out.push((s.clone(), k, a)),
                Binding::Object(a) => {
                    out.push((s.clone(), k, serde_json::Value::Object(a).to_string()))
                }
            }
        }
    }
    out
}

/// The GPUI key tab a section applies in. `global` is the window itself,
/// not "no tab": GPUI ranks a binding without one above every other, so
/// it would beat `layout:` (same depth, added earlier) and only lose to
/// `terminal` and `mod:` by order.
fn tab(section: &str) -> Result<KeyBindingContextPredicate, String> {
    use KeyBindingContextPredicate::{Equal, Identifier};
    match section {
        "global" => Ok(Identifier("Herdr".into())),
        "terminal" => Ok(Identifier("Terminal".into())),
        s => match (s.strip_prefix("mod:"), s.strip_prefix("layout:")) {
            (Some(p), _) if !p.is_empty() => Ok(Equal("mod".into(), p.to_owned().into())),
            // While layouts/<name>.json is shown (the window's tab says which).
            (_, Some(l)) if !l.is_empty() => Ok(Equal("layout".into(), l.to_owned().into())),
            _ => Err(format!(
                "unknown section {s:?}: use \"global\", \"terminal\", \"layout:<name>\" or \"mod:<name>\""
            )),
        },
    }
}

// Limit saved shortcut migrations to keys.json. A live mod named `start`
// must still be addressable by the regular command dispatcher.
fn saved_action(action: &str) -> String {
    if action == "mod.open:start" {
        return "tab.new".into();
    }
    let command = |a: &str| crate::commands::find(crate::commands::action_name(a)).is_some();
    for (old, new) in [("project.", "space."), ("context.", "tab.")] {
        if let Some(rest) = action.strip_prefix(old) {
            let renamed = format!("{new}{rest}");
            // Only a command that was renamed: a mod named `project` keeps its own.
            if command(&renamed) && !command(action) {
                return renamed;
            }
        }
    }
    action.to_owned()
}

/// A mod's command whose mod is gone (0.1.x's `ribbon.next`): bound to nothing.
fn gone_mod(action: &str) -> bool {
    let name = crate::commands::action_name(action);
    crate::commands::find(name).is_none()
        && name.split_once('.').is_some_and(|(m, _)| {
            !m.starts_with("frame-") && !crate::workspace::mods_dir().join(m).is_dir()
        })
}

fn valid_action(action: &str) -> bool {
    let name = crate::commands::action_name(action);
    crate::commands::find(name).is_some()
        || action == "terminal"
        || action.starts_with("send:")
        || name
            .split_once('.')
            .is_some_and(|(m, c)| !m.is_empty() && !c.is_empty())
}

// Parse an explicit file independently of optional mods in the installed home.
#[cfg(test)]
pub fn parse(text: &str, cx: &App) -> Result<Vec<KeyBinding>, String> {
    compile(decode(text)?, cx).map(|(bindings, _)| bindings)
}

fn installed(mut sections: Sections) -> Sections {
    for keys in sections.values_mut() {
        keys.retain(|_, binding| match binding {
            Binding::Object(_) => true,
            Binding::String(action) => {
                *action = saved_action(action);
                !gone_mod(action)
            }
        });
    }
    sections
}

fn shell_action(action: &str) -> Box<dyn gpui::Action> {
    #[cfg(target_os = "macos")]
    if let Some(native) = crate::platform::macos::action(action) {
        return native;
    }
    Box::new(ShellAction::new(action.to_owned()))
}

fn bindings(sections: &Sections, cx: &App) -> Result<Vec<KeyBinding>, String> {
    let mut out = Vec::new();
    let mut problems = Vec::new();
    for (section, keys) in sections {
        let predicate = match tab(section) {
            Ok(c) => Some(Rc::new(c)),
            Err(e) => {
                problems.push(e);
                continue;
            }
        };
        for (keys, action) in keys {
            let action: Box<dyn gpui::Action> = match action {
                Binding::Object(value) => Box::new(CommandBinding {
                    command: CommandBinding::parse(value),
                }),
                Binding::String(action) if action == "terminal" => {
                    if section == "global" {
                        continue;
                    }
                    Box::new(NoAction)
                }
                Binding::String(action) if valid_action(action) => shell_action(action),
                Binding::String(action) => {
                    problems.push(format!("{section}.{keys}: unknown action {action:?}"));
                    continue;
                }
            };
            let binding = KeyBinding::load_with_dummy_mapper(
                keys,
                action,
                predicate.clone(),
                false,
                None,
                cx.platform_info().os,
            );
            match binding {
                Ok(b) => out.push(b),
                Err(e) => problems.push(format!("{section}.{keys}: {e}")),
            }
        }
    }
    if problems.is_empty() {
        Ok(out)
    } else {
        Err(problems.join("; "))
    }
}
