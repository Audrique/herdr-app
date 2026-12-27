use super::type_declarations;
use crate::{FrozenComponentRegistry, quickjs::modules::BUILTIN_SPECIFIERS};
use std::{
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
};

#[cfg(test)]
mod tests;

const FILE_NAME: &str = "gpui-kit.d.ts";
const CONFIG_FILE_NAME: &str = "jsconfig.json";
const TYPESCRIPT_CONFIG_FILE_NAME: &str = "tsconfig.json";

/// Generate types once for the root and every nested directory importing builtins.
/// Continue after a failed write and report the first error.
pub fn write_type_declarations(
    root: &Path,
    components: &FrozenComponentRegistry,
) -> io::Result<Vec<PathBuf>> {
    fs::create_dir_all(root)?;
    let declarations = type_declarations(components);
    let mut written = Vec::new();
    let mut first_error = None;
    let mut record = |result| match result {
        Ok(Some(path)) => written.push(path),
        Ok(None) => {}
        Err(error) => {
            first_error.get_or_insert(error);
        }
    };

    record(write_editor_config(root));
    record(refresh(root, &declarations));
    for directory in directories_importing_builtins(root) {
        if directory != root {
            record(refresh(&directory, &declarations));
        }
    }

    first_error.map_or(Ok(written), Err)
}

// Existing editor configuration belongs to the user, including dangling links.
fn write_editor_config(directory: &Path) -> io::Result<Option<PathBuf>> {
    let path = directory.join(CONFIG_FILE_NAME);
    match fs::symlink_metadata(directory.join(TYPESCRIPT_CONFIG_FILE_NAME)) {
        Ok(_) => return Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    match fs::File::create_new(&path) {
        Ok(mut file) => {
            file.write_all(include_bytes!("jsconfig.json"))?;
            Ok(Some(path))
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(None),
        Err(error) => Err(error),
    }
}

fn refresh(directory: &Path, current: &str) -> io::Result<Option<PathBuf>> {
    let path = directory.join(FILE_NAME);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if !metadata.is_file() => {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("refusing to replace non-file {}", path.display()),
            ));
        }
        Ok(metadata)
            if metadata.len() == current.len() as u64
                && fs::read_to_string(&path).is_ok_and(|committed| committed == current) =>
        {
            return Ok(None);
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    herdr_storage::replace_file(&path, |file| file.write_all(current.as_bytes()))?;
    Ok(Some(path))
}

fn directories_importing_builtins(root: &Path) -> Vec<PathBuf> {
    const MAX_DEPTH: usize = 8;
    const MAX_FILES: usize = 4_096;
    const SKIPPED: [&str; 2] = ["node_modules", "target"];

    let mut found = Vec::new();
    let mut pending = vec![(root.to_path_buf(), 0usize)];
    let mut seen = 0usize;

    while let Some((directory, depth)) = pending.pop() {
        let mut imports = false;

        for entry in fs::read_dir(&directory).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();

            if name.starts_with('.') || SKIPPED.contains(&name.as_ref()) {
                continue;
            }

            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if !file_type.is_file() && !file_type.is_dir() {
                continue;
            }

            if file_type.is_dir() {
                if depth < MAX_DEPTH {
                    pending.push((path, depth + 1));
                }
                continue;
            }

            seen += 1;
            if seen > MAX_FILES {
                return found;
            }

            if !imports
                && matches!(
                    path.extension().and_then(|extension| extension.to_str()),
                    Some("js" | "mjs")
                )
                && fs::read_to_string(&path).is_ok_and(|source| imports_builtin(&source))
            {
                imports = true;
            }
        }

        if imports {
            found.push(directory);
        }
    }

    found
}

fn imports_builtin(source: &str) -> bool {
    BUILTIN_SPECIFIERS.iter().any(|specifier| {
        source.contains(&format!("\"{specifier}\"")) || source.contains(&format!("'{specifier}'"))
    })
}
