//! Preserve literal guest paths. Translate mounted drives with the selected
//! distribution's own wslpath, then cache only absolute results.
use super::{
    active, host_command,
    process::{WSL_TIMEOUT, decode_output, require_success, run},
};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Guest,
    Host,
}

impl Direction {
    fn flag(self) -> &'static str {
        match self {
            Self::Guest => "-u",
            Self::Host => "-w",
        }
    }

    fn absolute(self, path: &str) -> bool {
        match self {
            Self::Guest => path.starts_with('/'),
            Self::Host => {
                if let Some(unc) = path.strip_prefix(r"\\").or_else(|| path.strip_prefix("//")) {
                    return unc
                        .split(['\\', '/'])
                        .take(2)
                        .filter(|s| !s.is_empty())
                        .count()
                        == 2;
                }
                matches!(path.as_bytes(),[drive,b':',b'\\'|b'/',..] if drive.is_ascii_alphabetic())
            }
        }
    }
}

const PATH_CACHE_CAP: usize = 512;
type PathKey = (String, Direction, String);
type PathCache = Mutex<VecDeque<(PathKey, String)>>;
static PATH_CACHE: PathCache = Mutex::new(VecDeque::new());

fn cached_path(
    cache: &PathCache,
    distro: &str,
    direction: Direction,
    path: &str,
    convert: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    let key = (distro.to_owned(), direction, path.to_owned());
    if let Some((_, value)) = cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(k, _)| *k == key)
    {
        return Ok(value.clone());
    }
    // Do not hold the lock while WSL starts; unrelated conversions can proceed.
    let value = convert()?;
    let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
    if !cache.iter().any(|(k, _)| *k == key) {
        if cache.len() >= PATH_CACHE_CAP {
            cache.pop_front();
        }
        cache.push_back((key, value.clone()));
    }
    Ok(value)
}

/// A path already in this distro's namespace; no process or mount guesses needed.
pub(crate) fn guest_path(path: &Path, distro: &str) -> Option<String> {
    let s = path.to_string_lossy();
    if s.starts_with('/') && !s.starts_with("//") {
        return Some(s.into_owned());
    }
    let normalized = s.replace('\\', "/");
    // File dialogs and canonicalize may return Windows verbatim paths.
    let normalized = if let Some(rest) = normalized.strip_prefix("//?/UNC/") {
        format!("//{rest}")
    } else {
        normalized
            .strip_prefix("//?/")
            .unwrap_or(&normalized)
            .to_owned()
    };
    for prefix in ["//wsl.localhost/", "//wsl$/"] {
        if normalized
            .get(..prefix.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
        {
            let rest = &normalized[prefix.len()..];
            let (d, tail) = rest.split_once('/').unwrap_or((rest, ""));
            if d.eq_ignore_ascii_case(distro) {
                let tail = tail.trim_start_matches('/');
                return Some(if tail.is_empty() {
                    "/".into()
                } else {
                    format!("/{tail}")
                });
            }
        }
    }
    None
}

fn linux_path_with(
    path: &Path,
    distro: &str,
    convert: impl FnOnce(&str) -> Result<String, String>,
) -> Result<String, String> {
    match guest_path(path, distro) {
        Some(path) => Ok(path),
        None => convert(&path.to_string_lossy()),
    }
}

/// Converts a host path using the selected distro's actual automount configuration.
fn linux_path(path: &Path, distro: &str) -> Result<String, String> {
    linux_path_with(path, distro, |path| {
        convert_path(path, distro, Direction::Guest)
    })
}

fn convert_path(path: &str, distro: &str, direction: Direction) -> Result<String, String> {
    cached_path(&PATH_CACHE, distro, direction, path, || {
        let mut cmd = host_command();
        cmd.args(["-d", distro, "-e", "wslpath", "-a", direction.flag(), path]);
        let out = run(cmd, WSL_TIMEOUT)?;
        if !out.status.success() {
            return Err(format!(
                "Cannot convert {path} for WSL: {}",
                decode_output(&out.stderr).trim()
            ));
        }
        converted_path(&out.stdout, path, direction)
    })
}

fn converted_path(bytes: &[u8], path: &str, direction: Direction) -> Result<String, String> {
    let text = decode_output(bytes);
    let text = text.strip_suffix('\n').unwrap_or(&text);
    if !direction.absolute(text) {
        return Err(format!("WSL did not return an absolute path for {path}"));
    }
    Ok(text.to_owned())
}

fn host_path_with(
    path: &Path,
    convert: impl FnOnce(&str) -> Result<String, String>,
) -> Result<PathBuf, String> {
    let s = path.to_string_lossy();
    if !s.starts_with('/') || s.starts_with("//") {
        return Ok(path.to_path_buf());
    }
    // Windows normalizes these before the WSL server sees them. In particular,
    // `link/..` must not lose Linux's symlink and mount-boundary semantics, and
    // `note ` or `note.` must not alias the separate guest file `note`.
    if s.contains('\\')
        || s.split('/').any(|part| {
            part == ".." || (part != "." && (part.ends_with(' ') || part.ends_with('.')))
        })
    {
        return Err("Cannot access a WSL path containing a literal backslash, '..', or a name ending in a space or period through Windows. Use a guest command instead.".into());
    }
    convert(&s).map(PathBuf::from)
}

/// Uses actual mounts: UNC for guest files, host drives for DrvFs files (which
/// cannot be opened through WSL's UNC share on Windows).
fn host_path(path: &Path, distro: &str) -> Result<PathBuf, String> {
    host_path_with(path, |path| convert_path(path, distro, Direction::Host))
}

pub fn host_path_if_active(path: &Path) -> Result<PathBuf, String> {
    active().map_or_else(|| Ok(path.to_path_buf()), |d| host_path(path, d))
}

pub fn file_link_paths(path: &Path) -> Result<(PathBuf, PathBuf), String> {
    let Some(distro) = active() else {
        return Ok((path.to_path_buf(), path.to_path_buf()));
    };
    let guest = path.to_string_lossy();
    if !guest.starts_with('/')
        || guest.starts_with("//")
        || !guest.split('/').any(|part| part == "..")
    {
        return Ok((host_path(path, distro)?, path.to_path_buf()));
    }
    // Resolve in the guest first so that a symlink followed by ".." keeps
    // its Linux meaning when handed to the Windows opener.
    let mut cmd = host_command();
    cmd.args(["-d", distro, "-e", "realpath", &guest]);
    let out = run(cmd, WSL_TIMEOUT)?;
    require_success(&out, "Cannot resolve file link in WSL")?;
    let resolved = std::str::from_utf8(&out.stdout)
        .ok()
        .and_then(|path| path.strip_suffix('\n'))
        .filter(|path| path.starts_with('/'))
        .ok_or("WSL did not return an absolute UTF-8 path for the file link")?;
    let resolved = PathBuf::from(resolved);
    Ok((host_path(&resolved, distro)?, resolved))
}

pub fn linux_path_if_active(path: &Path) -> Result<String, String> {
    active().map_or_else(
        || Ok(path.to_string_lossy().into_owned()),
        |d| linux_path(path, d),
    )
}
