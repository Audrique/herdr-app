//! Resolve manifest packages once for the runtime and editor.
mod editor;
#[cfg(test)]
pub(crate) mod fixture;
mod git;
mod package;
#[cfg(test)]
mod tests;

use super::manifest::{GitDependency, Manifest};
use anyhow::{Result, bail};
use std::{collections::BTreeMap, path::PathBuf};

pub(crate) struct GitDependencyStore {
    root: PathBuf,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct MaterializedDependency {
    pub(crate) root: PathBuf,
    pub(crate) entry: PathBuf,
}

impl GitDependencyStore {
    pub(crate) fn for_user() -> Result<Self> {
        Self::for_user_with_environment(|variable| std::env::var_os(variable))
    }

    fn for_user_with_environment(
        environment: impl Fn(&str) -> Option<std::ffi::OsString>,
    ) -> Result<Self> {
        let Some((variable, home)) = ["HOME", "USERPROFILE"].into_iter().find_map(|variable| {
            environment(variable)
                .filter(|value| !value.is_empty())
                .map(|value| (variable, PathBuf::from(value)))
        }) else {
            bail!(
                "cannot locate the Git dependency cache: HOME or USERPROFILE must name an absolute user directory"
            );
        };
        if !home.is_absolute() {
            bail!(
                "cannot locate the Git dependency cache: {variable} must be an absolute path, got `{}`",
                home.display()
            );
        }
        Ok(Self::new(
            home.join(".gpui-shell").join("cache").join("dependencies"),
        ))
    }

    pub(crate) fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn materialize(
        &self,
        name: &str,
        dependency: &GitDependency,
    ) -> Result<MaterializedDependency> {
        let root = git::checkout(&self.root, name, dependency)?;
        let entry = package::resolve_entry(name, dependency.entry(), &root)?;
        Ok(MaterializedDependency { root, entry })
    }

    pub(crate) fn materialize_all(
        &self,
        manifest: &Manifest,
    ) -> Result<BTreeMap<String, MaterializedDependency>> {
        manifest
            .dependencies()
            .iter()
            .map(|(name, dependency)| {
                self.materialize(name, dependency)
                    .map(|materialized| (name.clone(), materialized))
            })
            .collect()
    }
}
