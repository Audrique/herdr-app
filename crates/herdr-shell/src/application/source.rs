use super::{
    dependencies::{GitDependencyStore, MaterializedDependency},
    manifest::Manifest,
};
use anyhow::{Context as _, Result, bail};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// A checked entry and its manifest from the same read. Desktop can examine
/// requests before the loader fetches any dependencies or runs a script.
#[derive(Debug)]
pub struct ApplicationSource {
    pub(super) root: PathBuf,
    pub(super) entry: String,
    manifest: Option<Manifest>,
}

impl ApplicationSource {
    pub fn open(path: &Path) -> Result<Self> {
        Self::resolve(path, None)
    }

    pub(crate) fn for_entry(path: &Path, entry: &str) -> Result<Self> {
        Self::resolve(path, Some(entry))
    }

    fn resolve(path: &Path, entry: Option<&str>) -> Result<Self> {
        let dir = if path.is_file() {
            path.parent()
                .filter(|dir| !dir.as_os_str().is_empty())
                .unwrap_or(Path::new("."))
        } else {
            path
        };
        if !dir.try_exists()? {
            bail!("`{}` does not exist", path.display());
        }
        let root = dir
            .canonicalize()
            .with_context(|| format!("cannot read `{}`", dir.display()))?;
        let manifest = Manifest::read_optional(&root)?;
        let entry = entry
            .or_else(|| manifest.as_ref().map(Manifest::entry))
            .unwrap_or("main.js");
        if !root.join(entry).is_file() {
            bail!("{}", missing_entry_message(&root, entry));
        }
        Ok(Self {
            root,
            entry: entry.to_owned(),
            manifest,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn manifest(&self) -> Option<&Manifest> {
        self.manifest.as_ref()
    }
    pub(crate) fn entry(&self) -> &str {
        &self.entry
    }

    pub(crate) fn dependencies(
        &self,
        store: &GitDependencyStore,
    ) -> Result<BTreeMap<String, MaterializedDependency>> {
        match &self.manifest {
            Some(manifest) => store.materialize_all(manifest),
            None => Ok(BTreeMap::new()),
        }
    }
}

fn missing_entry_message(root: &Path, entry: &str) -> String {
    let mut message = format!(
        "no `{entry}` in {}

An application directory must contain {entry},          which default-exports a view class.",
        root.display()
    );

    let nested: Vec<PathBuf> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|item| item.path())
        .filter(|path| path.join(entry).is_file())
        .collect();

    match nested.as_slice() {
        [] => {}
        [only] => {
            message.push_str(&format!(
                "

Did you mean `{}`?",
                only.display()
            ));
        }
        several => {
            message.push_str(
                "

Applications found below this directory:",
            );
            for path in several {
                message.push_str(&format!(
                    "
  {}",
                    path.display()
                ));
            }
        }
    }

    message
}
