//! A mod store is a bounded JSON object. Import and live writes use the
//! same encoding, owner permissions and durable replacement.
use serde_json::Value as Json;
use std::io::{Read, Write};
use std::path::Path;

pub const MAX_STORE_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_STORE_KEYS: usize = 4096;
pub const MAX_STORE_VALUE_BYTES: usize = 1024 * 1024;

/// Absence is distinct from an empty store when importing existing data.
pub fn load(path: &Path) -> Result<Option<serde_json::Map<String, Json>>, String> {
    let read_error = |error| format!("cannot read `{}`: {error}", path.display());
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(read_error(error)),
    };
    let size = file.metadata().map_err(read_error)?.len();
    if size > MAX_STORE_BYTES {
        return Err(store_too_large(path, size));
    }
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(MAX_STORE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(read_error)?;
    if bytes.len() as u64 > MAX_STORE_BYTES {
        return Err(store_too_large(path, bytes.len() as u64));
    }
    let values = serde_json::from_slice(&bytes)
        .map_err(|error| format!("`{}` is not a valid store file: {error}", path.display()))?;
    encode(&values)?;
    Ok(Some(values))
}

/// Use the actual persisted representation for both validation and saving.
pub fn encode(values: &serde_json::Map<String, Json>) -> Result<Vec<u8>, String> {
    if values.len() > MAX_STORE_KEYS {
        return Err(format!("store exceeded the {MAX_STORE_KEYS}-key limit"));
    }
    for (key, value) in values {
        let size = serde_json::to_vec(value)
            .map_err(|error| format!("cannot encode store value `{key}`: {error}"))?
            .len();
        if size > MAX_STORE_VALUE_BYTES {
            return Err(format!(
                "store value `{key}` is {size} bytes, over the \
                 {MAX_STORE_VALUE_BYTES}-byte per-value limit"
            ));
        }
    }
    let body = serde_json::to_vec_pretty(values)
        .map_err(|error| format!("cannot encode the store: {error}"))?;
    let size = body.len() as u64;
    if size > MAX_STORE_BYTES {
        return Err(format!(
            "store is {size} bytes, over the {MAX_STORE_BYTES}-byte limit"
        ));
    }
    Ok(body)
}

fn store_too_large(path: &Path, size: u64) -> String {
    format!(
        "store `{}` is {size} bytes, over the {MAX_STORE_BYTES}-byte limit",
        path.display()
    )
}

pub fn persist(path: &Path, body: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create `{}`: {error}", parent.display()))?;
    }
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let suffix = format!("tmp.{}", std::process::id());
    super::with_sibling(path, &suffix, &mut options, |mut file, temporary| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(body)?;
        file.sync_all()?;
        drop(file);
        replace_file(temporary, path)
    })
    .map_err(|error| format!("cannot write `{}`: {error}", path.display()))?;
    sync_parent(path)
}

#[cfg(unix)]
fn sync_parent(path: &Path) -> Result<(), String> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|error| format!("cannot sync `{}`: {error}", parent.display()))
}

#[cfg(not(unix))]
fn sync_parent(_: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn replace_file(temporary: &Path, path: &Path) -> std::io::Result<()> {
    std::fs::rename(temporary, path)
}

#[cfg(target_os = "windows")]
fn replace_file(temporary: &Path, path: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows::{
        Win32::Storage::FileSystem::{
            MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
        },
        core::PCWSTR,
    };

    let temporary = temporary
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let path = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();

    unsafe {
        MoveFileExW(
            PCWSTR(temporary.as_ptr()),
            PCWSTR(path.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
        .map_err(std::io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn persisted_store_is_private_to_its_owner() {
        use std::os::unix::fs::PermissionsExt as _;

        let directory =
            std::env::temp_dir().join(format!("gpui-shell-private-store-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("test directory");
        let path = directory.join("store.json");
        persist(&path, br#"{"token":"secret"}"#).expect("persist private store");

        let mode = std::fs::metadata(&path)
            .expect("store metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "store files may contain OAuth tokens");

        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn saving_never_deletes_an_existing_temporary_file() {
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!("herdr-store-collision-{pid}"));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("store.json");
        let taken = [
            dir.join(format!("store.json.tmp.{pid}.0")),
            dir.join(format!("store.json.tmp.{pid}")),
        ];
        for file in &taken {
            std::fs::write(file, "recover me").unwrap();
        }
        let result = persist(&path, b"{}");
        for file in taken {
            assert_eq!(std::fs::read_to_string(file).unwrap(), "recover me");
        }
        result.unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn persist_replaces_an_existing_store() {
        let directory =
            std::env::temp_dir().join(format!("gpui-shell-replace-store-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("test directory");
        let path = directory.join("store.json");

        persist(&path, br#"{"revision":1}"#).expect("first persist");
        persist(&path, br#"{"revision":2}"#).expect("replacement persist");

        assert_eq!(
            std::fs::read(&path).expect("persisted store"),
            br#"{"revision":2}"#
        );
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn encoded_store_aggregate_is_bounded() {
        let values = (0..MAX_STORE_KEYS)
            .map(|index| (index.to_string(), Json::String("x".repeat(2048))))
            .collect();
        let error = encode(&values).expect_err("aggregate limit must reject");
        assert!(
            error.contains("store is") && error.contains("byte limit"),
            "{error}"
        );
    }

    #[test]
    fn concurrent_persists_use_distinct_temporary_paths() {
        let dir = std::env::temp_dir().join(format!("herdr-store-parallel-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("settings.json");
        let suffix = format!("tmp.{}", std::process::id());
        crate::with_sibling(
            &path,
            &suffix,
            &mut std::fs::OpenOptions::new(),
            |mut first, pending| {
                assert_eq!(pending.parent(), path.parent());
                first.write_all(b"first")?;
                drop(first);
                persist(&path, b"second").unwrap();
                assert_eq!(std::fs::read(&path)?, b"second");
                assert_eq!(std::fs::read(pending)?, b"first");
                replace_file(pending, &path)
            },
        )
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
