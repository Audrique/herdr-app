mod patch;
#[cfg(test)]
mod tests;

use super::{LayoutOption, Node};
use patch::Patch;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Sets(BTreeMap<String, Vec<Patch>>);

pub struct Projection {
    pub tree: Node,
    applied: Vec<Patch>,
    suppressed: Vec<Suppression>,
    missing_blocks: BTreeMap<String, String>,
}

#[derive(PartialEq, Eq)]
enum Suppression {
    Block(String),
    Float(String),
}

impl Sets {
    pub(super) fn read(raw: &Value, option: &LayoutOption) -> Result<Self, String> {
        let values = raw.as_object().ok_or("set must be an object")?;
        values
            .iter()
            .map(|(value, nodes)| {
                let valid = match option {
                    LayoutOption::Switch { .. } => matches!(value.as_str(), "off" | "on"),
                    LayoutOption::Choice { choices, .. } => {
                        choices.iter().any(|choice| &choice.value == value)
                    }
                };
                if !valid {
                    return Err(format!("set has an unknown value {value:?}"));
                }
                let nodes = nodes
                    .as_object()
                    .ok_or_else(|| format!("set {value:?} must map node ids to fields"))?;
                let patches = nodes
                    .iter()
                    .map(|(id, raw)| {
                        Patch::read(id, raw)
                            .map_err(|error| format!("set {value:?}, node {id:?}: {error}"))
                    })
                    .collect::<Result<_, String>>()?;
                Ok((value.clone(), patches))
            })
            .collect::<Result<_, _>>()
            .map(Self)
    }

    pub(super) fn remove_target(&mut self, id: &str, raw: &mut Value) {
        for (value, patches) in &mut self.0 {
            patches.retain(|patch| patch.id != id);
            if let Some(nodes) = raw["set"][value].as_object_mut() {
                nodes.remove(id);
            }
        }
    }

    pub(super) fn validate(&self, root: &Node) -> Result<(), String> {
        for (value, patches) in &self.0 {
            for patch in patches {
                let id = &patch.id;
                let mut targets = root
                    .walk()
                    .into_iter()
                    .filter(|node| !id.is_empty() && node.id == *id);
                let target = targets
                    .next()
                    .ok_or_else(|| format!("set {value:?}: unknown node {id:?}"))?;
                if targets.next().is_some() {
                    return Err(format!("set {value:?}: ambiguous node {id:?}"));
                }
                patch
                    .edit(&mut target.clone())
                    .map_err(|error| format!("set {value:?}, node {id:?}: {error}"))?;
            }
        }
        Ok(())
    }
}

impl LayoutOption {
    fn set_values(&self) -> (&str, Vec<&str>) {
        match self {
            Self::Switch { default, .. } => {
                (if *default { "on" } else { "off" }, vec!["off", "on"])
            }
            Self::Choice {
                default, choices, ..
            } => (
                default,
                choices.iter().map(|choice| choice.value.as_str()).collect(),
            ),
        }
    }
}

struct Dependency<'a> {
    path: Vec<&'a str>,
    name: &'a str,
    optional: bool,
    float: Option<&'a str>,
}

impl Node {
    fn has_option_sets(&self) -> bool {
        self.option_entries()
            .any(|entry| entry.sets.0.values().any(|patches| !patches.is_empty()))
    }

    fn mod_dependencies(&self) -> Vec<Dependency<'_>> {
        use crate::layout::{Content, Header, HeaderContent, Kind};

        fn header_mod(header: &Header) -> Option<&str> {
            match &header.content {
                HeaderContent::Mod { name, .. } => Some(name),
                _ => None,
            }
        }

        fn visit<'a>(
            node: &'a Node,
            path: &mut Vec<&'a str>,
            optional: bool,
            hideable: &BTreeSet<&str>,
            result: &mut Vec<Dependency<'a>>,
        ) {
            path.push(&node.id);
            let optional = optional || node.hidden || hideable.contains(node.id.as_str());
            let header = match &node.kind {
                Kind::Stack { header, .. } => header.as_ref(),
                _ => node.tab_frame().and_then(|frame| frame.header.as_ref()),
            };
            if let Some(name) = header.and_then(header_mod) {
                result.push(Dependency {
                    path: path.clone(),
                    name,
                    optional: false,
                    float: None,
                });
            }
            if let Some(Content::Mod { name, .. }) = node.content() {
                result.push(Dependency {
                    path: path.clone(),
                    name,
                    optional,
                    float: None,
                });
            }
            for float in &node.floating {
                if let Content::Mod { name, .. } = &float.content {
                    result.push(Dependency {
                        path: path.clone(),
                        name,
                        optional: optional || float.hidden,
                        float: Some(&float.id),
                    });
                }
            }
            for child in node.children() {
                visit(child, path, optional, hideable, result);
            }
            path.pop();
        }

        let hideable = self
            .option_entries()
            .flat_map(|entry| entry.sets.0.values().flatten())
            .filter(|patch| patch.hidden() == Some(true))
            .map(|patch| patch.id.as_str())
            .collect();
        let mut dependencies = Vec::new();
        visit(self, &mut Vec::new(), false, &hideable, &mut dependencies);
        dependencies
    }

    pub fn project_options(
        &self,
        authored: &Node,
        values: &Value,
        installed: impl Fn(&str) -> bool,
    ) -> Option<Projection> {
        if !self.has_option_sets() {
            return None;
        }
        let dependencies: Vec<_> = authored
            .mod_dependencies()
            .into_iter()
            .filter(|dep| dep.optional && !installed(dep.name))
            .collect();
        let options: Vec<_> = self
            .option_entries()
            .filter(|entry| !entry.sets.0.is_empty())
            .filter_map(|entry| {
                let option = entry.supported.as_ref()?;
                let (default, choices) = option.set_values();
                let selected = match &values[&entry.key] {
                    Value::Bool(true) => "on",
                    Value::Bool(false) => "off",
                    Value::String(value) => value,
                    _ => return None,
                };
                Some((entry, default, choices, selected))
            })
            .collect();
        let patches_for = |index: usize, value: &str| {
            options[index]
                .0
                .sets
                .0
                .get(value)
                .map_or(&[][..], Vec::as_slice)
        };
        let mut active: Vec<_> = options
            .iter()
            .map(|(_, _, _, selected)| Some(*selected))
            .collect();
        let missing_blocks = dependencies
            .iter()
            .filter(|dep| dep.float.is_none())
            .map(|dep| (dep.path.last().unwrap().to_string(), dep.name.to_owned()))
            .collect();
        let mut suppressed = Vec::new();
        if !dependencies.is_empty() {
            let clicked: BTreeMap<_, _> = self
                .walk()
                .into_iter()
                .map(|node| (node.id.as_str(), node.hidden))
                .collect();
            let visibility = |override_value: Option<(usize, &str)>, active: &[Option<&str>]| {
                let mut hidden = clicked.clone();
                for (index, selected) in active.iter().enumerate() {
                    let selected = override_value
                        .filter(|(other, _)| *other == index)
                        .map(|(_, value)| value)
                        .or(*selected);
                    if let Some(value) = selected {
                        for patch in patches_for(index, value) {
                            if let Some(value) = patch.hidden() {
                                hidden.insert(&patch.id, value);
                            }
                        }
                    }
                }
                hidden
            };
            let floats: BTreeMap<_, _> = self
                .walk()
                .into_iter()
                .flat_map(|node| &node.floating)
                .map(|float| (float.id.as_str(), float.hidden))
                .collect();
            let visible = |dependency: &Dependency<'_>, hidden: &BTreeMap<&str, bool>| {
                if let Some(float) = dependency.float
                    && floats.get(float) != Some(&false)
                {
                    return false;
                }
                dependency
                    .path
                    .iter()
                    .all(|id| hidden.get(id) == Some(&false))
            };
            let requested = active.clone();
            for (index, (entry, default, choices, selected)) in options.iter().enumerate() {
                if !entry
                    .sets
                    .0
                    .values()
                    .flatten()
                    .any(|patch| patch.hidden().is_some())
                {
                    continue;
                }
                let trials: Vec<_> = choices
                    .iter()
                    .map(|value| visibility(Some((index, value)), &requested))
                    .collect();
                let mut blocked = BTreeSet::new();
                for (value, trial) in choices.iter().zip(&trials) {
                    let missing =
                        dependencies
                            .iter()
                            .filter(|dep| visible(dep, trial))
                            .any(|dep| {
                                trials.iter().any(|other| !visible(dep, other))
                                    || patches_for(index, value).iter().any(|patch| {
                                        patch.hidden() == Some(false)
                                            && dep.path.contains(&patch.id.as_str())
                                    })
                            });
                    if missing {
                        blocked.insert(*value);
                    }
                }
                if blocked.contains(*selected) {
                    active[index] = std::iter::once(default)
                        .chain(choices)
                        .copied()
                        .find(|value| !blocked.contains(*value));
                }
            }
            let final_visibility = visibility(None, &active);
            suppressed.extend(
                dependencies
                    .iter()
                    .filter(|dep| visible(dep, &final_visibility))
                    .map(|dep| match dep.float {
                        Some(id) => Suppression::Float(id.to_owned()),
                        None => Suppression::Block(dep.path.last().unwrap().to_string()),
                    }),
            );
        }
        let mut tree = self.clone();
        let mut applied = Vec::new();
        for (index, value) in active.into_iter().enumerate() {
            if let Some(value) = value {
                for patch in patches_for(index, value) {
                    patch.apply(&mut tree);
                    applied.push(patch.clone());
                }
            }
        }
        for item in &suppressed {
            match item {
                Suppression::Block(id) => {
                    if let Some(node) = tree.find_mut(id) {
                        node.hidden = true;
                    }
                }
                Suppression::Float(id) => {
                    if let Some(float) = tree.find_float_mut(id) {
                        float.hidden = true;
                    }
                }
            }
        }
        Some(Projection {
            tree,
            applied,
            suppressed,
            missing_blocks,
        })
    }
}

impl Projection {
    pub fn effects_changed(previous: Option<&Self>, next: Option<&Self>) -> bool {
        fn effects(projection: Option<&Projection>) -> (&[Patch], &[Suppression]) {
            projection.map_or((&[], &[]), |p| (&p.applied, &p.suppressed))
        }
        effects(previous) != effects(next)
    }

    pub fn binds(&self, node: &str, field: &str) -> bool {
        self.applied
            .iter()
            .any(|patch| patch.id == node && patch.binds(field))
    }

    pub fn missing_mod(&self, node: &str) -> Option<&str> {
        self.missing_blocks.get(node).map(String::as_str)
    }
}
