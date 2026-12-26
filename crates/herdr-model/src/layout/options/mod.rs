mod projection;
pub use projection::Projection;

use super::Node;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct OptionChoice {
    value: String,
    label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum LayoutOption {
    Switch {
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        default: bool,
    },
    Choice {
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        default: String,
        choices: Vec<OptionChoice>,
    },
}

impl LayoutOption {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            Self::Switch { label, .. } | Self::Choice { label, .. } if label.trim().is_empty() => {
                Err("label must not be empty")
            }
            Self::Choice {
                default, choices, ..
            } => {
                if !(2..=6).contains(&choices.len()) {
                    return Err("a choice needs two to six values");
                }
                let mut values = BTreeSet::new();
                for choice in choices {
                    if choice.value.trim().is_empty() || choice.label.trim().is_empty() {
                        return Err("choice values and labels must not be empty");
                    }
                    if !values.insert(&choice.value) {
                        return Err("choice values must be unique");
                    }
                }
                if !values.contains(default) {
                    return Err("default must be one of the choice values");
                }
                Ok(())
            }
            Self::Switch { .. } => Ok(()),
        }
    }

    fn resolve(&self, saved: &Value) -> Value {
        match self {
            Self::Switch { default, .. } => Value::Bool(saved.as_bool().unwrap_or(*default)),
            Self::Choice {
                default, choices, ..
            } => {
                let value = saved
                    .as_str()
                    .filter(|value| choices.iter().any(|choice| choice.value == *value));
                Value::String(value.unwrap_or(default).to_owned())
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct LayoutOptionEntry {
    key: String,
    raw: Value,
    supported: Option<LayoutOption>,
    sets: projection::Sets,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct LayoutOptions(Vec<LayoutOptionEntry>);

impl Serialize for LayoutOptions {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|entry| (&entry.key, &entry.raw)))
    }
}

pub(super) fn read_options<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<LayoutOptions>, D::Error> {
    struct OptionsVisitor;

    impl<'de> serde::de::Visitor<'de> for OptionsVisitor {
        type Value = Option<LayoutOptions>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a map of layout options")
        }

        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut map: M,
        ) -> Result<Self::Value, M::Error> {
            use serde::de::Error;
            let mut options = Vec::new();
            let mut keys = BTreeSet::new();
            while let Some(key) = map.next_key::<String>()? {
                let mut bytes = key.bytes();
                if !bytes
                    .next()
                    .is_some_and(|b| b.is_ascii_lowercase() || b == b'_')
                    || !bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                {
                    return Err(M::Error::custom(format!(
                        "option key {key:?} must match ^[a-z_][a-z0-9_]*$"
                    )));
                }
                if key == "__proto__" {
                    return Err(M::Error::custom("option key __proto__ is reserved"));
                }
                if !keys.insert(key.clone()) {
                    return Err(M::Error::custom(format!("duplicate option {key:?}")));
                }
                let raw = map.next_value::<Value>()?;
                let kind = raw.get("kind").and_then(Value::as_str).ok_or_else(|| {
                    M::Error::custom(format!("option {key:?}: kind must be a string"))
                })?;
                let supported = if matches!(kind, "switch" | "choice") {
                    let option = serde_json::from_value::<LayoutOption>(raw.clone())
                        .map_err(|error| M::Error::custom(format!("option {key:?}: {error}")))?;
                    option
                        .validate()
                        .map_err(|error| M::Error::custom(format!("option {key:?}: {error}")))?;
                    Some(option)
                } else {
                    None
                };
                let sets = match (raw.get("set"), &supported) {
                    (Some(set), Some(option)) => projection::Sets::read(set, option)
                        .map_err(|error| M::Error::custom(format!("option {key:?}: {error}")))?,
                    _ => projection::Sets::default(),
                };
                options.push(LayoutOptionEntry {
                    key,
                    raw,
                    supported,
                    sets,
                });
            }
            Ok(Some(LayoutOptions(options)))
        }
    }

    deserializer.deserialize_map(OptionsVisitor)
}

impl LayoutOptions {
    pub(super) fn remove_targets(&mut self, subtree: &Node) {
        for node in subtree.walk() {
            for entry in &mut self.0 {
                entry.sets.remove_target(&node.id, &mut entry.raw);
            }
        }
    }
}

impl Node {
    pub(super) fn validate_option_sets(&self) -> Result<(), String> {
        for entry in self.option_entries() {
            entry
                .sets
                .validate(self)
                .map_err(|error| format!("option {:?}: {error}", entry.key))?;
        }
        Ok(())
    }

    pub fn resolve_options(&self, saved: &Value) -> Value {
        Value::Object(
            self.option_entries()
                .filter_map(|entry| {
                    let option = entry.supported.as_ref()?;
                    Some((entry.key.clone(), option.resolve(&saved[&entry.key])))
                })
                .collect(),
        )
    }

    fn option_entries(&self) -> impl Iterator<Item = &LayoutOptionEntry> {
        self.options.iter().flat_map(|options| &options.0)
    }

    pub fn skipped_options(&self) -> impl Iterator<Item = String> {
        self.option_entries()
            .filter(|entry| entry.supported.is_none())
            .map(|entry| {
                format!(
                    "option {:?} skipped: unknown kind {}",
                    entry.key, entry.raw["kind"]
                )
            })
    }
}

#[cfg(test)]
mod tests;
