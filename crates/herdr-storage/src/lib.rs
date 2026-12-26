//! File updates shared by Desktop and its mod runtime.

pub mod store;

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Follow file symlinks, including relative links and links to missing files.
pub fn resolve_target(path: &Path) -> std::io::Result<PathBuf> {
    let mut target = path.to_path_buf();
    for _ in 0..40 {
        match std::fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.is_symlink() => {
                let link = std::fs::read_link(&target)?;
                target = target.parent().unwrap_or(Path::new("")).join(link);
            }
            Ok(_) => return Ok(target),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(target),
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("Too many symlinks"))
}

// Reserve even backup names. A dangling link, a second writer or a stale
// file from an earlier process with our PID can already own the first name.
fn with_sibling<T>(
    path: &Path,
    suffix: &str,
    options: &mut OpenOptions,
    use_file: impl FnOnce(File, &Path) -> io::Result<T>,
) -> io::Result<T> {
    let mut name = path.as_os_str().to_os_string();
    name.push(".");
    name.push(suffix);
    let mut candidate = PathBuf::from(&name);
    let mut next = 2;
    loop {
        match options.create_new(true).write(true).open(&candidate) {
            Ok(file) => {
                let result = use_file(file, &candidate);
                if result.is_err() {
                    let _ = fs::remove_file(candidate);
                }
                return result;
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                candidate = PathBuf::from(&name);
                candidate.as_mut_os_string().push(format!("-{next}"));
                next += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

/// Publish a complete file at this exact path. Screenshots replace the destination
/// entry, whereas settings writes follow the user's symlinks first.
pub fn replace_file(
    path: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let mut options = OpenOptions::new();
    let permissions = match fs::symlink_metadata(path) {
        Ok(existing) if existing.is_file() => {
            // Don't expose the contents of a private file through the temporary file.
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            Some(existing.permissions())
        }
        Ok(_) => None,
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let suffix = format!("tmp.{}", std::process::id());
    with_sibling(path, &suffix, &mut options, |mut file, tmp| {
        write(&mut file)?;
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }
        drop(file);
        fs::rename(tmp, path)
    })
}

pub fn write_atomic(path: &Path, body: impl AsRef<[u8]>) -> io::Result<()> {
    replace_file(&resolve_target(path)?, |file| file.write_all(body.as_ref()))
}

pub fn move_aside(path: &Path, tag: &str) -> io::Result<PathBuf> {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    move_to_backup(path, &format!("{tag}-{}", stamp.as_secs()))
}

pub fn move_to_backup(path: &Path, suffix: &str) -> io::Result<PathBuf> {
    fs::symlink_metadata(path)?;
    with_sibling(path, suffix, &mut OpenOptions::new(), |file, backup| {
        drop(file);
        fs::rename(path, backup)?;
        Ok(backup.to_owned())
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn atomic_write_skips_temporary_files_it_did_not_create() {
        let dir = std::env::temp_dir().join(format!("herdr-reservation-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("shared.json");
        let taken = dir.join(format!("shared.json.tmp.{}", std::process::id()));
        std::fs::write(&taken, "unsaved").unwrap();

        let result = write_atomic(&path, "new");
        assert_eq!(std::fs::read_to_string(&taken).unwrap(), "unsaved");
        result.unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "new");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn backup_preserves_existing_copies_and_dangling_links() {
        let dir = std::env::temp_dir().join(format!("herdr-backup-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("keys.json");
        let taken = dir.join("keys.json.reset-1");
        symlink("gone", &taken).unwrap();
        for index in 2..=3 {
            fs::write(&path, format!("original {index}")).unwrap();
            let backup = move_to_backup(&path, "reset-1").unwrap();
            assert_eq!(backup, dir.join(format!("keys.json.reset-1-{index}")));
            assert!(!path.exists());
        }
        assert_eq!(fs::read_link(taken).unwrap(), Path::new("gone"));
        assert_eq!(
            fs::read_to_string(dir.join("keys.json.reset-1-2")).unwrap(),
            "original 2"
        );
        assert_eq!(
            fs::read_to_string(dir.join("keys.json.reset-1-3")).unwrap(),
            "original 3"
        );
        assert_eq!(
            move_aside(&path, "reset").unwrap_err().kind(),
            ErrorKind::NotFound
        );
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_write_leaves_the_previous_file_and_no_temporary_copy() {
        let dir = std::env::temp_dir().join(format!("herdr-failed-write-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("shot.png");
        fs::write(&path, "previous").unwrap();
        let result = replace_file(&path, |file| {
            file.write_all(b"partial")?;
            Err(io::Error::other("write failed"))
        });
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "previous");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let link = dir.join("linked.png");
        symlink(&path, &link).unwrap();
        replace_file(&link, |file| file.write_all(b"new")).unwrap();
        assert_eq!(fs::read_to_string(&link).unwrap(), "new");
        assert_eq!(fs::read_to_string(&path).unwrap(), "previous");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn atomic_write_preserves_symlink_chains_and_dangling_targets() {
        let root = std::env::temp_dir().join(format!(
            "herdr-persist-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let links = root.join("links");
        std::fs::create_dir_all(&links).unwrap();
        let target = root.join("settings.json");
        let intermediate = links.join("intermediate");
        let link = root.join("settings-link.json");
        symlink("../settings.json", &intermediate).unwrap();
        symlink(&intermediate, &link).unwrap();

        for body in ["created", "updated"] {
            write_atomic(&link, body).unwrap();
            assert_eq!(std::fs::read_to_string(&target).unwrap(), body);
            assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
            assert!(
                std::fs::symlink_metadata(&intermediate)
                    .unwrap()
                    .is_symlink()
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn atomic_write_keeps_the_files_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("herdr-persist-mode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("settings.json");
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        write_atomic(&file, "created").unwrap();
        let fresh = mode(&file);
        for kept in [0o600, 0o640, 0o644] {
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(kept)).unwrap();
            write_atomic(&file, "updated").unwrap();
            assert_eq!(mode(&file), kept, "{kept:o} after a rewrite");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "updated");
        }
        // Through a link, the target's permissions are the ones kept.
        let link = root.join("link.json");
        symlink(&file, &link).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        write_atomic(&link, "linked").unwrap();
        assert_eq!(mode(&file), 0o600);
        // A new file takes the process's default, as before.
        let new = root.join("new.json");
        write_atomic(&new, "new").unwrap();
        assert_eq!(mode(&new), fresh);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn atomic_write_rejects_symlink_cycles() {
        let link = std::env::temp_dir().join(format!("herdr-persist-cycle-{}", std::process::id()));
        symlink(&link, &link).unwrap();
        assert!(write_atomic(&link, "ignored").is_err());
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        std::fs::remove_file(link).unwrap();
    }
}
