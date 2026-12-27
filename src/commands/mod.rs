//! Every command the app runs, defined once. Keys, menus, mods and
//! `herdr-app do` all run these; key checks, `herdr-app commands` and the docs come
//! from this list. Mods' own commands are `<mod>.<command>`.

pub(crate) mod cli;
pub(crate) mod control;

use serde_json::{Value, json};

mod catalog;

pub(crate) use catalog::{COMMANDS, Command, Document};

pub fn find(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name == name)
}

pub(crate) fn action_name(action: &str) -> &str {
    action.split_once(':').map_or(action, |(name, _)| name)
}

pub(crate) enum Invocation<'a> {
    Desktop(&'static Command, Value),
    Mod(&'a str, &'a str),
}

/// Expand key shorthand once, before the window resolves the live target.
/// Mod commands keep their complete payload for nextCommand().
pub(crate) fn invocation(action: &str, mut args: Value) -> Result<Invocation<'_>, String> {
    let name = action_name(action);
    let Some(command) = find(name) else {
        return action
            .split_once('.')
            .map(|(module, method)| Invocation::Mod(module, method))
            .ok_or_else(|| unknown(action));
    };
    if let Some((_, payload)) = action.split_once(':') {
        let Value::Object(expanded) = shorthand(command, payload) else {
            return Err(format!(
                "{name}: unexpected shorthand argument; valid arguments: none"
            ));
        };
        match &mut args {
            Value::Null => args = Value::Object(expanded),
            Value::Object(extra) => {
                for (key, value) in expanded {
                    extra.entry(key).or_insert(value);
                }
            }
            _ => {}
        }
    }
    validate_args(command, &args)?;
    Ok(Invocation::Desktop(command, args))
}

pub(crate) fn unknown(action: &str) -> String {
    format!(
        "unknown command {action:?}: see `herdr-app commands`; a mod's are <mod>.<command> and need the mod loaded"
    )
}

/// A key's `name:value` shorthand: the value fills the first argument (a
/// number fills `index` when there is one).
pub fn shorthand(c: &Command, value: &str) -> Value {
    let index = value
        .parse::<u64>()
        .ok()
        .filter(|_| c.args.iter().any(|a| a.name == "index"));
    match (index, c.args.first()) {
        (Some(i), _) => json!({ "index": i }),
        (None, Some(a)) => json!({ a.name: value }),
        (None, None) => Value::Null,
    }
}

/// Reject misspelled arguments before a command can use its current-target default.
/// Null is the argument-free form used by keys and mods.
pub fn validate_args(c: &Command, args: &Value) -> Result<(), String> {
    let valid = || {
        if c.args.is_empty() {
            "none".into()
        } else {
            c.args.iter().map(|a| a.name).collect::<Vec<_>>().join(", ")
        }
    };
    match args {
        Value::Null => Ok(()),
        Value::Object(args) => {
            let unknown: Vec<_> = args
                .keys()
                .filter(|key| !c.args.iter().any(|a| a.name == key.as_str()))
                .map(String::as_str)
                .collect();
            if !unknown.is_empty() {
                return Err(format!(
                    "{}: unknown argument(s): {}; valid arguments: {}",
                    c.name,
                    unknown.join(", "),
                    valid()
                ));
            }
            for (key, value) in args {
                if matches!(
                    key.as_str(),
                    "id" | "pane" | "space" | "terminal" | "target"
                ) && !value.is_string()
                    && !value.is_null()
                {
                    return Err(format!(
                        "{}: argument {key} must be a string (or null to omit it)",
                        c.name
                    ));
                }
            }
            Ok(())
        }
        _ => Err(format!(
            "{}: arguments must be an object; valid arguments: {}",
            c.name,
            valid()
        )),
    }
}

/// The first required argument that's missing (an empty string counts as missing).
pub fn missing(c: &Command, args: &Value) -> Option<&'static str> {
    c.args
        .iter()
        .filter(|a| a.required)
        .map(|a| a.name)
        .find(|k| match args.get(k) {
            None | Some(Value::Null) => true,
            Some(Value::String(s)) => s.trim().is_empty(),
            _ => false,
        })
}

/// The list as data, for `herdr-app commands` and mods.
pub fn listing() -> Value {
    json!(COMMANDS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_blocks_do_not_redirect_implicit_pane_commands() {
        let needs = |name, args| find(name).unwrap().needs_model_pane(&args, false);
        for name in [
            "pane.split",
            "pane.close",
            "pane.zoom",
            "pane.swap",
            "pane.rename",
            "pane.resize",
            "terminal.show",
        ] {
            assert!(needs(name, json!({})), "{name}");
            assert!(needs(name, json!({"pane": null})), "{name}");
            assert!(!needs(name, json!({"pane": "explicit"})), "{name}");
        }
        let go = find("pane.go").unwrap();
        assert!(go.needs_model_pane(&json!({"pane": "explicit"}), false));
        assert!(!go.needs_model_pane(&json!({}), true));
        for name in ["terminal.open", "terminal.keep"] {
            for place in ["right", "down"] {
                assert!(needs(name, json!({"place": place})), "{name} {place}");
            }
            assert!(!needs(name, json!({})), "{name}");
            assert!(!needs(name, json!({"place":"tab"})), "{name}");
        }
        for name in [
            "pane.focus",
            "terminal.copy",
            "terminal.paste",
            "terminal.paste_image",
            "terminal.right_click",
        ] {
            assert!(!needs(name, json!({})), "{name}");
        }
    }

    #[test]
    fn command_input_preserves_literal_payloads_and_validates_explicit_overrides() {
        let Invocation::Desktop(spec, args) =
            invocation("tab.select:2", json!({"index": 4})).unwrap()
        else {
            panic!("native command");
        };
        assert_eq!(spec.name, "tab.select");
        assert_eq!(args, json!({"index": 4}));
        let Invocation::Desktop(_, args) = invocation("space.new:work:db", Value::Null).unwrap()
        else {
            panic!("native command");
        };
        assert_eq!(args, json!({"name":"work:db"}));
        assert!(invocation("space.close:old", json!({"id": 0})).is_err());
        assert!(invocation("space.close:old", json!(false)).is_err());
        assert!(invocation("space.close:old", json!({"typo": 0})).is_err());
        assert!(invocation("app.help:unknown", Value::Null).is_err());
        assert!(matches!(
            invocation("nix-whistle.mode:whistle", Value::Null),
            Ok(Invocation::Mod("nix-whistle", "mode:whistle"))
        ));
        assert!(
            matches!(invocation("mod.open:start", Value::Null), Ok(Invocation::Desktop(command, _)) if command.name == "mod.open")
        );
    }

    #[test]
    fn retired_desktop_actions_are_absent_from_the_command_catalog() {
        for name in [
            "app.palette",
            "app.feedback",
            "app.whats_new",
            "app.check_updates",
            "app.download_update",
            "app.update",
            "app.update_core",
            "app.theme",
            "app.zoom_in",
            "app.zoom_out",
            "app.zoom_reset",
            "layout.switch",
            "layout.clone",
        ] {
            assert!(find(name).is_none(), "{name} is still callable");
        }
        for name in ["app.settings", "mod.open", "terminal.search", "pane.zoom"] {
            assert!(find(name).is_some(), "{name} must remain available");
        }
    }

    /// The guide agents read (written to the home folder) names every command.
    #[test]
    fn the_guide_names_every_command() {
        let guide = include_str!("../../defaults/AGENTS.md");
        let missing: Vec<&str> = COMMANDS
            .iter()
            .map(|c| c.name)
            .filter(|n| !guide.contains(&format!("`{n}")))
            .collect();
        assert!(
            missing.is_empty(),
            "defaults/AGENTS.md (## Commands) doesn't name: {missing:?}"
        );
    }

    #[test]
    fn unknown_arguments_are_rejected_for_every_command() {
        for c in COMMANDS {
            let error = validate_args(c, &json!({ "typo": "target" })).unwrap_err();
            assert!(error.contains(c.name), "{error}");
            assert!(error.contains("unknown argument(s): typo"), "{error}");
            assert!(error.contains("valid arguments:"), "{error}");
            assert!(validate_args(c, &Value::Null).is_ok());
            assert!(validate_args(c, &json!({})).is_ok());
            assert!(validate_args(c, &json!(["target"])).is_err());
            let args: serde_json::Map<String, Value> = c
                .args
                .iter()
                .map(|a| (a.name.into(), json!("target")))
                .collect();
            assert!(validate_args(c, &Value::Object(args)).is_ok());
        }
        let close = find("space.close").unwrap();
        assert_eq!(
            validate_args(close, &json!({"space": "X", "confirmed": true})),
            Err("space.close: unknown argument(s): space; valid arguments: id, confirmed".into())
        );
        assert!(validate_args(close, &json!({"id": "X", "confirmed": true})).is_ok());
    }

    #[test]
    fn malformed_targets_cannot_fall_back_to_the_current_work() {
        for (name, arg) in [
            ("tab.close", "id"),
            ("pane.close", "pane"),
            ("space.close", "id"),
            ("tab.new", "space"),
            ("terminal.show", "terminal"),
            ("pane.swap", "pane"),
            ("pane.swap", "target"),
        ] {
            let c = find(name).unwrap();
            for value in [json!(123), json!(false), json!([]), json!({"id": "target"})] {
                let error = validate_args(c, &json!({arg: value})).unwrap_err();
                assert!(error.contains(name) && error.contains(arg), "{error}");
            }
            // Null keeps its existing omitted-argument meaning for optional targets.
            for value in [Value::Null, json!("target")] {
                assert!(validate_args(c, &json!({arg: value})).is_ok());
            }
        }
    }

    #[test]
    fn names_are_unique_and_shorthand_fills_the_first_argument() {
        let mut names: Vec<&str> = COMMANDS.iter().map(|c| c.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), COMMANDS.len());
        assert_eq!(
            shorthand(find("tab.select").unwrap(), "3"),
            json!({ "index": 3 })
        );
        assert_eq!(
            shorthand(find("agent.select").unwrap(), "3"),
            json!({ "index": 3 })
        );
        assert_eq!(
            shorthand(find("pane.split").unwrap(), "right"),
            json!({ "direction": "right" })
        );
        let move_ = find("space.move").unwrap();
        assert_eq!(
            missing(move_, &json!({ "id": " ", "index": 1 })),
            Some("id")
        );
        assert_eq!(missing(move_, &json!({ "id": "sp1", "index": 1 })), None);
        // Names are optional: none is Herdr's automatic one.
        assert_eq!(missing(find("space.new").unwrap(), &json!({})), None);
    }
}
