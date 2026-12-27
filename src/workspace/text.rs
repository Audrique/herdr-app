//! Bounded text snapshots shared by settings, browser configuration and mod edits.
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Mutex;

pub const LIMIT: u64 = 1024 * 1024;
static WRITES: Mutex<()> = Mutex::new(());
pub(crate) type ReadResult = Result<Option<String>, String>;

pub fn read(path: &Path) -> ReadResult {
    let open = || {
        if !std::fs::metadata(path)?.is_file() {
            return Err(std::io::Error::other("Not a regular file"));
        }
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // The path can be replaced with a pipe between metadata and open.
            options.custom_flags(libc::O_NONBLOCK);
        }
        let file = options.open(path)?;
        if !file.metadata()?.is_file() {
            return Err(std::io::Error::other("Not a regular file"));
        }
        Ok(file)
    };
    let file = match open() {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let mut text = String::new();
    file.take(LIMIT + 1)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() as u64 > LIMIT {
        return Err("Text file exceeds 1 MiB".into());
    }
    Ok(Some(text))
}

pub(crate) fn write(path: &Path, text: &str, expected: Option<&str>) -> Result<(), String> {
    write_in_namespace(path, text, expected, None)
}

pub(crate) fn write_in_namespace(
    path: &Path,
    text: &str,
    expected: Option<&str>,
    distro: Option<&str>,
) -> Result<(), String> {
    let _guard = WRITES.lock().map_err(|e| e.to_string())?;
    if text.len() as u64 > LIMIT || expected.is_some_and(|s| s.len() as u64 > LIMIT) {
        return Err("Text file exceeds 1 MiB".into());
    }
    // Guest writes must retain POSIX permissions. Do not save through UNC.
    if let Some(guest) = distro.and_then(|d| crate::platform::wsl::guest_path(path, d)) {
        return crate::platform::wsl::write_text(&guest, text, expected);
    }
    if read(path)?.as_deref() != expected {
        return Err(
            "The file changed outside Herdr. Reload before saving; your draft is still here."
                .into(),
        );
    }
    let parent = path.parent().ok_or("File needs a parent directory")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    if expected.is_none() {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        return f.write_all(text.as_bytes()).map_err(|e| e.to_string());
    }
    let target = herdr_storage::resolve_target(path).map_err(|e| e.to_string())?;
    herdr_storage::replace_file(&target, |file| {
        file.write_all(text.as_bytes())?;
        if read(&target).map_err(std::io::Error::other)?.as_deref() != expected {
            return Err(std::io::Error::other(
                "The file changed while saving. Reload before saving.",
            ));
        }
        Ok(())
    })
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guest_write_paths_preserve_linux_names_and_leave_host_files_native() {
        let host = Path::new(r"C:\Herdr\settings.json");
        let literal = Path::new(r"/home/alice/back\slash.txt");
        assert_eq!(crate::platform::wsl::guest_path(host, "Ubuntu"), None);
        assert_eq!(
            crate::platform::wsl::guest_path(literal, "Ubuntu").as_deref(),
            literal.to_str()
        );
    }

    #[test]
    fn creates_updates_and_rejects_stale_text() {
        let scratch = crate::test_home();
        let root = scratch.path();
        let path = root.join(".brain/todo.md");
        assert_eq!(read(&path).unwrap(), None);
        write(&path, "- [ ] Task\n", None).unwrap();
        assert!(write(&path, "overwrite", None).is_err());
        write(&path, "- [x] Task\n", Some("- [ ] Task\n")).unwrap();
        assert!(write(&path, "stale", Some("- [ ] Task\n")).is_err());
        assert_eq!(read(&path).unwrap().unwrap(), "- [x] Task\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_to_a_fifo_is_rejected_without_waiting_for_a_writer() {
        use std::{
            ffi::CString,
            os::unix::{ffi::OsStrExt, fs::symlink},
            time::Duration,
        };
        let scratch = crate::test_home();
        let root = scratch.path();
        let fifo = root.join("pipe");
        let path = CString::new(fifo.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
        let link = root.join("preview");
        symlink(fifo, &link).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(read(&link));
        });
        let result = rx.recv_timeout(Duration::from_secs(2));
        assert_eq!(result.unwrap().unwrap_err(), "Not a regular file");
    }
}
