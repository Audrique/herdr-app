//! Remap the toolkit actions registered on this platform. Preserve each
//! action's payload, predicate and priority, including text input semantics.
use super::client::{Aliases, stroke};
use super::dialog::safe_in_text;
use gpui::{App, KeyBinding, OperatingSystem};
use std::collections::{BTreeMap, BTreeSet};

pub(super) type Widgets = BTreeMap<String, Aliases>;

pub(super) struct KitKeys {
    original: Vec<KeyBinding>,
    active: Vec<KeyBinding>,
}
impl gpui::Global for KitKeys {}

impl KitKeys {
    pub(super) fn get(cx: &mut App) -> &mut Self {
        if !cx.has_global::<Self>() {
            let original: Vec<_> = cx.key_bindings().borrow().bindings().cloned().collect();
            cx.set_global(Self {
                active: original.clone(),
                original,
            });
        }
        cx.global_mut::<Self>()
    }

    pub(super) fn active(&self) -> Vec<KeyBinding> {
        self.active.clone()
    }

    pub(super) fn apply(
        &mut self,
        overrides: &Widgets,
        os: OperatingSystem,
        listing: &mut super::Listing,
    ) -> Result<(), String> {
        let (bindings, keys) = remap(&self.original, overrides, os)?;
        for (context, group) in keys {
            let section = format!("widgets.{context}");
            for (name, aliases) in group {
                for key in aliases {
                    listing.push((section.clone(), key, name.clone()));
                }
            }
        }
        self.active = bindings;
        Ok(())
    }
}

fn name(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_uppercase() && !out.is_empty() {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

// Actions such as Enter and Confirm use the same Rust type for several
// different operations. Name them by the original action, before remapping.
fn identify(binding: &KeyBinding) -> Option<(String, String)> {
    let context = binding.predicate()?.to_string();
    let [key] = binding.keystrokes() else {
        return None;
    };
    let m = &key.inner().modifiers;
    let action = binding.action().name().rsplit("::").next()?;
    if context == "Select && !Input" && action == "Confirm" {
        return Some(("select".into(), "open".into()));
    }
    if !context.chars().all(|c| c.is_ascii_alphanumeric()) || action == "NoAction" {
        return None;
    }
    let id = match action {
        "Enter" if m.shift => "shift-submit".into(),
        "Enter" if m.control || m.platform => "secondary-submit".into(),
        "Enter" => "submit".into(),
        "Confirm" if m.control || m.platform => "secondary-confirm".into(),
        _ => name(action),
    };
    Some((name(&context), id))
}

fn remap(
    stock: &[KeyBinding],
    overrides: &Widgets,
    os: OperatingSystem,
) -> Result<(Vec<KeyBinding>, Widgets), String> {
    let mut groups = Widgets::new();
    let ids: Vec<_> = stock.iter().map(identify).collect();
    for (binding, id) in stock.iter().zip(&ids) {
        if let Some((context, action)) = id {
            groups
                .entry(context.clone())
                .or_default()
                .entry(action.clone())
                .or_default()
                .push(binding.keystrokes()[0].inner().unparse(os));
        }
    }
    let mut changed = BTreeSet::new();
    for (context, requested) in overrides {
        let group = groups
            .get_mut(context)
            .ok_or_else(|| format!("unknown widget {context}"))?;
        for (action, keys) in requested {
            let current = group
                .get_mut(action)
                .ok_or_else(|| format!("unknown action widgets.{context}.{action}"))?;
            if current != keys {
                current.clone_from(keys);
                changed.insert((context.clone(), action.clone()));
            }
        }
        let mut assigned = BTreeMap::new();
        for (action, keys) in group {
            for key in keys {
                let path = format!("widgets.{context}.{action}");
                let parsed = stroke(key, os).map_err(|error| format!("{path}: {error}"))?;
                if context == "input" && !safe_in_text(&parsed) {
                    return Err(format!("{path} would intercept text input on {key:?}"));
                }
                if let Some(other) = assigned.insert(parsed.unparse(os), path.clone()) {
                    return Err(format!("{key} is assigned to both {other} and {path}"));
                }
            }
        }
    }
    let mut result = Vec::new();
    let mut emitted = BTreeSet::new();
    for (binding, id) in stock.iter().zip(ids) {
        // PopoverContent suppresses the parent popover's confirm keys while
        // its body is focused. Move these guards with their trigger.
        let guard = binding.action().as_any().is::<gpui::NoAction>()
            && binding
                .predicate()
                .is_some_and(|p| p.to_string() == "PopoverContent");
        let target = if guard {
            Some(("popover".into(), "confirm".into()))
        } else {
            id
        };
        let Some((context, action)) = target.filter(|id| changed.contains(id)) else {
            result.push(binding.clone());
            continue;
        };
        if !emitted.insert((guard, context.clone(), action.clone())) {
            continue;
        }
        for key in &groups[&context][&action] {
            result.push(
                KeyBinding::load_with_dummy_mapper(
                    key,
                    binding.action().boxed_clone(),
                    binding.predicate(),
                    false,
                    binding.action_input(),
                    os,
                )
                .map_err(|error| format!("widgets.{context}.{action}: {error}"))?,
            );
        }
    }
    Ok((result, groups))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[gpui::test]
    fn native_overrides_retain_action_payloads_predicates_and_unrelated_bindings(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_base::init);
        cx.read(|cx| {
            let stock: Vec<_> = cx.key_bindings().borrow().bindings().cloned().collect();
            let os = cx.platform_info().os;
            let config = serde_json::from_value(json!({
                "input": {"submit":["f8"], "shift-submit":["f9"], "select-all":["f6","f7"], "redo":[]},
                "select": {"open":["f4"]}, "popover":{"confirm":["f5"]}
            })).unwrap();
            let (bindings, keys) = remap(&stock, &config, os).unwrap();
            assert!(keys["input"]["redo"].is_empty());
            for (context, action, key) in [
                ("input","submit","f8"), ("input","shift-submit","f9"), ("input","select-all","f6"), ("input","select-all","f7"),
                ("select","open","f4"), ("popover","confirm","f5"), ("root","tab","tab")
            ] {
                let matches = |b:&KeyBinding| identify(b) == Some((context.into(), action.into()));
                let old = stock.iter().find(|b| matches(b)).unwrap();
                let new = bindings.iter().find(|b| matches(b) && b.keystrokes()[0].inner().key == key);
                // The physical key no longer identifies the Enter variant after a remap.
                let new = new.or_else(|| bindings.iter().find(|b| b.keystrokes()[0].inner().key == key && b.action().partial_eq(old.action()))).unwrap();
                assert!(old.action().partial_eq(new.action()));
                assert_eq!(old.predicate(),new.predicate());
            }
            let guards:Vec<_> = bindings.iter().filter(|b| b.action().as_any().is::<gpui::NoAction>()).map(|b| b.keystrokes()[0].inner().key.as_str()).collect();
            assert_eq!(guards,["f5"]);
            let input=|key:&str| bindings.iter().any(|b| b.predicate().is_some_and(|p| p.to_string()=="Input") && b.keystrokes()[0].inner().unparse(os)==key);
            assert!(!input("enter") && !input("shift-enter"));
        });
    }

    #[gpui::test]
    fn invalid_widget_aliases_never_partially_replace_a_working_map(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_base::init);
        cx.update(|cx| {
            let os = cx.platform_info().os;
            let kit = KitKeys::get(cx);
            let mut rows = Vec::new();
            kit.apply(
                &serde_json::from_value(json!({"input":{"submit":["f8"]}})).unwrap(),
                os,
                &mut rows,
            )
            .unwrap();
            let size = rows.len();
            for value in [
                json!({"unknown":{"copy":["f5"]}}),
                json!({"input":{"unknown":[]}}),
                json!({"input":{"submit":["left"]}}),
                json!({"input":{"submit":["S"]}}),
                json!({"input":{"submit":["ctrl-f4","ctrl-f4"]}}),
                json!({"input":{"copy":["bad name"]}}),
            ] {
                let bad = serde_json::from_value(value).unwrap();
                assert!(kit.apply(&bad, os, &mut rows).is_err());
                assert_eq!(rows.len(), size);
                assert!(
                    kit.active()
                        .iter()
                        .any(|b| b.keystrokes()[0].inner().key == "f8")
                );
            }
            kit.apply(&Widgets::default(), os, &mut rows).unwrap();
            assert!(
                !kit.active()
                    .iter()
                    .any(|b| b.keystrokes()[0].inner().key == "f8")
            );
        });
    }

    #[cfg(target_os = "linux")]
    #[gpui::test]
    fn linux_reference_matches_installed_widgets_and_preserves_every_binding(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_base::init);
        cx.read(|cx| {
            let reference: serde_json::Value =
                serde_json::from_str(include_str!("../../docs/keybindings.json")).unwrap();
            let expected: Widgets = serde_json::from_value(reference["widgets"].clone()).unwrap();
            let original: Vec<_> = cx.key_bindings().borrow().bindings().cloned().collect();
            let (_, defaults) = remap(&original, &Widgets::new(), OperatingSystem::Linux).unwrap();
            assert_eq!(expected, defaults);
            let (effective, _) = remap(&original, &expected, OperatingSystem::Linux).unwrap();
            assert_eq!(original.len(), effective.len());
            for (before, after) in original.iter().zip(&effective) {
                assert!(before.action().partial_eq(after.action()));
                assert_eq!(before.keystrokes(), after.keystrokes());
                assert_eq!(before.predicate(), after.predicate());
            }
        });
    }
}
