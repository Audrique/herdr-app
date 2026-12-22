//! Validate all dialog keys together. GPUI handles dismissal and traversal
//! before scripted views see a keystroke. Both layers use this same table.
use super::client::{Aliases, same, stroke};
use gpui::{KeyBinding, KeyBindingContextPredicate, Keystroke, OperatingSystem};
use herdr_shell::action::ShellAction;
use std::rc::Rc;

pub(super) struct Dialog {
    pub(super) aliases: Aliases,
    bindings: Vec<KeyBinding>,
}
impl gpui::Global for Dialog {}

pub(super) fn safe_in_text(stroke: &Keystroke) -> bool {
    let m = &stroke.modifiers;
    m.control || m.alt || m.platform || (stroke.key.chars().count() > 1 && stroke.key != "space")
}

impl Dialog {
    pub(super) fn compile(overrides: &Aliases, os: OperatingSystem) -> Result<Self, String> {
        let mut aliases: Aliases =
            serde_json::from_str(include_str!("dialog.json")).expect("valid dialog aliases");
        for (name, keys) in overrides {
            let item = aliases
                .get_mut(name)
                .ok_or_else(|| format!("unknown action dialog.{name}"))?;
            item.clone_from(keys);
        }
        let mut bindings = Vec::new();
        let mut assigned = Vec::new();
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
                if let Some((_, other)) = assigned.iter().find(|(k, _)| same(k, &parsed)) {
                    return Err(format!(
                        "{key} is assigned to both dialog.{other} and dialog.{name}"
                    ));
                }
                assigned.push((parsed, name));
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
        Ok(Self { aliases, bindings })
    }

    pub(super) fn describe(&self, out: &mut super::Listing) {
        for (name, keys) in &self.aliases {
            for key in keys {
                out.push(("dialog".into(), key.clone(), format!("dialog.{name}")));
            }
        }
    }

    pub(super) fn bindings(cx: &gpui::App) -> Vec<KeyBinding> {
        match cx.try_global::<Self>() {
            Some(dialog) => dialog.bindings.clone(),
            None => {
                Self::compile(&Aliases::new(), cx.platform_info().os)
                    .expect("valid default dialog keys")
                    .bindings
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_and_scripted_dialog_keys_share_one_scope() {
        let compile =
            |json| Dialog::compile(&serde_json::from_str(json).unwrap(), OperatingSystem::Linux);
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
