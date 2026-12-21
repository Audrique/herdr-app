//! Validate all dialog keys together. GPUI handles dismissal and traversal
//! before scripted views see a keystroke. Both layers use this same table.
use super::client::{Aliases, same, stroke};
use gpui::{
    App, KeyBinding, KeyBindingContextPredicate, KeybindingKeystroke, Keystroke, OperatingSystem,
};
use herdr_shell::action::ShellAction;
use std::rc::Rc;

pub(super) struct Dialog {
    pub(super) aliases: Aliases,
    bindings: Vec<KeyBinding>,
    actions: Vec<(KeybindingKeystroke, String)>,
    find_hints: [String; 3],
}
impl gpui::Global for Dialog {}

pub(super) fn safe_in_text(stroke: &Keystroke) -> bool {
    let m = &stroke.modifiers;
    m.control || m.alt || m.platform || (stroke.key.chars().count() > 1 && stroke.key != "space")
}

impl Dialog {
    pub(super) fn compile(
        overrides: &Aliases,
        os: OperatingSystem,
        input: Option<&Aliases>,
    ) -> Result<Self, String> {
        let mut aliases: Aliases =
            serde_json::from_str(include_str!("dialog.json")).expect("valid dialog aliases");
        for (name, keys) in overrides {
            let item = aliases
                .get_mut(name)
                .ok_or_else(|| format!("unknown action dialog.{name}"))?;
            item.clone_from(keys);
        }
        let mut bindings = Vec::new();
        let mut actions = Vec::<(KeybindingKeystroke, String)>::new();
        for (name, keys) in &aliases {
            let native = match name.as_str() {
                "cancel" => Some(("Overlay", "overlay.close")),
                "next" => Some(("WhistleDialog", "dialog.next")),
                "previous" => Some(("WhistleDialog", "dialog.previous")),
                _ => None,
            };
            for key in keys {
                let parsed = stroke(key, os).map_err(|e| format!("dialog.{name}: {e}"))?;
                if (native.is_some() || name == "close-tab") && !safe_in_text(&parsed) {
                    return Err(format!(
                        "dialog.{name} would intercept text input on {key:?}"
                    ));
                }
                if let Some((_, other)) = actions.iter().find(|(k, _)| same(k.inner(), &parsed)) {
                    return Err(format!(
                        "{key} is assigned to both dialog.{other} and dialog.{name}"
                    ));
                }
                actions.push((KeybindingKeystroke::from_keystroke(parsed), name.clone()));
                if let Some((context, action)) = native {
                    bindings.push(
                        KeyBinding::load_with_dummy_mapper(
                            key,
                            Box::new(ShellAction::new(action)),
                            Some(Rc::new(KeyBindingContextPredicate::Identifier(
                                context.into(),
                            ))),
                            false,
                            None,
                            os,
                        )
                        .map_err(|e| format!("dialog.{name}: {e}"))?,
                    );
                }
            }
        }
        let find_hints = find_hints(&aliases, input);
        Ok(Self {
            aliases,
            bindings,
            actions,
            find_hints,
        })
    }

    fn action(&self, key: &Keystroke) -> Option<&str> {
        self.actions
            .iter()
            .find(|(binding, _)| key.should_match(binding))
            .map(|(_, action)| action.as_str())
    }

    pub(super) fn get(cx: &mut App) -> &Self {
        if !cx.has_global::<Self>() {
            cx.set_global(
                Self::compile(&Aliases::new(), cx.platform_info().os, None)
                    .expect("valid default dialog keys"),
            );
        }
        cx.global::<Self>()
    }

    pub(super) fn describe(&self, out: &mut super::Listing) {
        for (name, keys) in &self.aliases {
            for key in keys {
                out.push(("dialog".into(), key.clone(), format!("dialog.{name}")));
            }
        }
    }

    pub(super) fn bindings(&self) -> Vec<KeyBinding> {
        self.bindings.clone()
    }
}

// Use the same shortcuts in native Find as in scripted dialogs. Build
// compact hints once per reload and omit actions the user disabled.
fn find_hints(keys: &Aliases, inputs: Option<&Aliases>) -> [String; 3] {
    let label = |key: &String| {
        if key.chars().count() == 1 {
            key.clone()
        } else {
            super::shortcut_label(key)
        }
    };
    let dialog = |name: &str| keys.get(name).and_then(|keys| keys.first()).map(label);
    let input = |name: &str, fallback: &str| match inputs.and_then(|keys| keys.get(name)) {
        Some(aliases) => aliases.first().map(label),
        None => Some(super::shortcut_label(fallback)),
    };
    let pair = |a, b| {
        let keys = [dialog(a), dialog(b)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        (!keys.is_empty()).then(|| keys.join("/"))
    };
    let hints = |items: &[(Option<String>, &str)]| {
        items
            .iter()
            .filter_map(|(key, name)| key.as_ref().map(|key| format!("{key}  {name}")))
            .collect::<Vec<_>>()
            .join(" · ")
    };
    let movement = (pair("left", "right"), "Move");
    let matches = (pair("down", "up"), "Match");
    [
        hints(&[
            (input("submit", "enter"), "Next"),
            (input("shift-submit", "shift-enter"), "Previous"),
            (dialog("cancel"), "Close"),
        ]),
        hints(&[(dialog("edit"), "Edit"), movement.clone(), matches.clone()]),
        hints(&[movement, matches, (dialog("pick"), "Select")]),
    ]
}

pub(crate) fn action<'a>(cx: &'a mut App, key: &Keystroke) -> Option<&'a str> {
    Dialog::get(cx).action(key)
}

pub(crate) fn find_hint(cx: &mut App, control: Option<usize>) -> String {
    let index = match control {
        None => 0,
        Some(0) => 1,
        Some(_) => 2,
    };
    Dialog::get(cx).find_hints[index].clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_find_uses_the_same_dialog_aliases_and_effective_editor_hints() {
        let keys = serde_json::from_str(
            r#"{"cancel":["f5"],"pick":["f8"],"edit":["q"],"right":["w"],"down":[]}"#,
        )
        .unwrap();
        let inputs = serde_json::from_str(r#"{"submit":["f9"],"shift-submit":[]}"#).unwrap();
        let dialog = Dialog::compile(&keys, OperatingSystem::Linux, Some(&inputs)).unwrap();
        let action =
            |key| dialog.action(&Keystroke::parse_with_os(key, OperatingSystem::Linux).unwrap());
        for unbound in ["enter", "escape", "j", "l", "i"] {
            assert_eq!(action(unbound), None);
        }
        assert_eq!(action("f5"), Some("cancel"));
        assert_eq!(action("f8"), Some("pick"));
        assert_eq!(action("q"), Some("edit"));
        assert_eq!(action("w"), Some("right"));
        assert_eq!(action("shift-g"), Some("last"));
        let mut dollar = Keystroke::parse("shift-4").unwrap();
        dollar.key_char = Some("$".into());
        assert_eq!(dialog.action(&dollar), Some("row-end"));
        assert_eq!(dialog.find_hints[0], "F9  Next · F5  Close");
        assert_eq!(dialog.find_hints[1], "q  Edit · h/w  Move · k  Match");
        assert!(dialog.find_hints[2].ends_with("F8  Select"));
    }

    #[test]
    fn native_and_scripted_dialog_keys_share_one_scope() {
        let compile = |json| {
            Dialog::compile(
                &serde_json::from_str(json).unwrap(),
                OperatingSystem::Linux,
                None,
            )
        };
        let dialog = compile(r#"{"previous":["ctrl-p"],"next":["ctrl-n"],"cancel":["escape","f8"],"edit":["e"],"filter":[]}"#).unwrap();
        assert_eq!(dialog.bindings.len(), 4);
        let mut listing = Vec::new();
        dialog.describe(&mut listing);
        assert!(listing.contains(&("dialog".into(), "e".into(), "dialog.edit".into())));
        assert!(listing.contains(&("dialog".into(), "f8".into(), "dialog.cancel".into())));
        assert!(
            !listing
                .iter()
                .any(|(_, k, _)| ["tab", "shift-tab", "/", "i"].contains(&k.as_str()))
        );
        for invalid in [
            r#"{"unknown":[]}"#,
            r#"{"up":["j"]}"#,
            r#"{"cancel":["x"]}"#,
            r#"{"next":["space"]}"#,
            r#"{"close-tab":["D"]}"#,
        ] {
            assert!(compile(invalid).is_err(), "{invalid}");
        }
    }
}
