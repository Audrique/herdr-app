//! Give editors the same bare imports as the runtime. Never claim installed packages.
use super::{GitDependencyStore, MaterializedDependency};
use anyhow::{Context as _, Result};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write as _},
    path::{Component, Path},
};

#[cfg(windows)]
use std::{fs::remove_dir as unlink, os::windows::fs::symlink_dir as link_dir};
#[cfg(unix)]
use std::{fs::remove_file as unlink, os::unix::fs::symlink as link_dir};

pub(super) const MARKER: &str = ".gpui-shell-link";

impl GitDependencyStore {
    pub(crate) fn link_for_editor(
        &self,
        app_root: &Path,
        dependencies: &BTreeMap<String, MaterializedDependency>,
    ) -> Result<usize> {
        let modules = app_root.join("node_modules");
        if !directory(&modules, !dependencies.is_empty())? {
            return Ok(0);
        }

        let cache = self.root.join("checkouts");
        let checkouts = cache.canonicalize().unwrap_or(cache);
        let mut linked = 0;
        'packages: for (name, dependency) in dependencies {
            let mut link = modules.clone();
            let mut parts = name.split('/').peekable();
            while let Some(part) = parts.next() {
                link.push(part);
                if parts.peek().is_some() && !directory(&link, true)? {
                    continue 'packages;
                }
            }
            if !clear_stale(&checkouts, &link, name, Some(dependency))? {
                continue;
            }

            // Windows without developer mode can deny symlinks. A re-export
            // still resolves the bare import, though not package subpaths.
            if let Err(error) = link_dir(&dependency.root, &link) {
                tracing::debug!("linking dependency `{name}` failed ({error}), using a re-export");
                write_stub(&link, name, dependency)
                    .with_context(|| format!("writing {}", link.display()))?;
            }
            linked += 1;
        }
        prune(&checkouts, &modules, dependencies);
        Ok(linked)
    }
}

fn directory(path: &Path, create: bool) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(meta) => Ok(meta.is_dir()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if create {
                fs::create_dir(path)?;
            }
            Ok(create)
        }
        Err(error) => Err(error),
    }
}

fn prune(
    checkouts: &Path,
    modules: &Path,
    dependencies: &BTreeMap<String, MaterializedDependency>,
) {
    let mut pending = vec![modules.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.strip_prefix(modules).ok().and_then(Path::to_str) else {
                continue;
            };
            let name = name.replace('\\', "/");
            if dependencies.contains_key(&name) {
                continue;
            }
            if dir == modules
                && entry.file_type().is_ok_and(|t| t.is_dir())
                && !path.join(MARKER).exists()
                && !path.join("package.json").exists()
            {
                pending.push(path);
                continue;
            }
            if let Err(error) = clear_stale(checkouts, &path, &name, None) {
                tracing::debug!("pruning editor link {}: {error}", path.display());
            }
        }
    }
}

// Only replace a link into checkouts/<remote>/<commit> or a pristine generated package.
fn clear_stale(
    checkouts: &Path,
    path: &Path,
    name: &str,
    next: Option<&MaterializedDependency>,
) -> Result<bool> {
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error.into()),
    };
    let owned = |target: &Path| {
        target.strip_prefix(checkouts).is_ok_and(|relative| {
            let mut parts = relative.components();
            matches!(
                (parts.next(), parts.next(), parts.next()),
                (Some(Component::Normal(_)), Some(Component::Normal(_)), None)
            )
        })
    };
    if meta.is_symlink() {
        let target = fs::read_link(path)?;
        if !owned(&target) || next.is_some_and(|d| d.root == target) {
            return Ok(false);
        }
        unlink(path)?;
    } else if meta.is_dir() {
        let Some(current) = read_stub(path, name) else {
            return Ok(false);
        };
        if !owned(&current.root) || next == Some(&current) {
            return Ok(false);
        }
        for file in [MARKER, "index.js", "package.json"] {
            fs::remove_file(path.join(file))?;
        }
        fs::remove_dir(path)?;
    } else {
        return Ok(false);
    }
    Ok(true)
}

fn files(name: &str, dependency: &MaterializedDependency) -> Result<[(&'static str, String); 3]> {
    let manifest =
        serde_json::json!({"name":name,"private":true,"type":"module","main":"index.js"});
    let entry = dependency.entry.to_string_lossy().replace('\\', "/");
    Ok([
        (
            "package.json",
            format!("{}\n", serde_json::to_string_pretty(&manifest)?),
        ),
        (
            "index.js",
            format!("export * from {};\n", serde_json::to_string(&entry)?),
        ),
        (MARKER, serde_json::to_string(dependency)?),
    ])
}

pub(super) fn write_stub(
    link: &Path,
    name: &str,
    dependency: &MaterializedDependency,
) -> Result<()> {
    let files = files(name, dependency)?;
    fs::create_dir(link)?;
    for (file, contents) in files {
        fs::File::create_new(link.join(file))?.write_all(contents.as_bytes())?;
    }
    Ok(())
}

fn read_stub(path: &Path, name: &str) -> Option<MaterializedDependency> {
    let marker = path.join(MARKER);
    let meta = marker.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 64 * 1024 {
        return None;
    }
    let current = serde_json::from_slice(&fs::read(marker).ok()?).ok()?;
    let expected = files(name, &current).ok()?;
    if fs::read_dir(path).ok()?.take(expected.len() + 1).count() != expected.len() {
        return None;
    }
    for (file, contents) in expected {
        let file = path.join(file);
        let meta = file.symlink_metadata().ok()?;
        if !meta.is_file()
            || meta.len() != contents.len() as u64
            || fs::read(file).ok()? != contents.as_bytes()
        {
            return None;
        }
    }
    Some(current)
}
