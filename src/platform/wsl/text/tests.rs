use super::*;
use std::path::Path;

#[test]
fn guest_saves_preserve_modes_links_and_reject_stale_content() {
    use std::os::unix::{
        ffi::OsStrExt,
        fs::{PermissionsExt, symlink},
    };
    let scratch = crate::test_home();
    let root = scratch.path();
    let save = |path: &Path, text: &str, expected| {
        write_text_with(Command::new("sh"), path.to_str().unwrap(), text, expected)
    };
    for mode in [0o600, 0o755] {
        let path = root.join(format!("日本語 ' $x back\\slash {mode}. \n"));
        save(&path, "original\n", None).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        let xattr = b"project";
        // SAFETY: the path, name and payload remain valid for the call.
        let set = unsafe {
            libc::setxattr(
                c_path.as_ptr(),
                c"user.herdr-test".as_ptr(),
                xattr.as_ptr().cast(),
                xattr.len(),
                0,
            )
        };
        assert_eq!(set, 0, "{}", std::io::Error::last_os_error());
        let link = root.join(format!("link-{mode}"));
        symlink(&path, &link).unwrap();
        save(&link, "new\0日本語\n", Some("original\n")).unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            mode
        );
        let mut copied = [0u8; 7];
        // SAFETY: the output buffer is writable for the size passed.
        let read = unsafe {
            libc::getxattr(
                c_path.as_ptr(),
                c"user.herdr-test".as_ptr(),
                copied.as_mut_ptr().cast(),
                copied.len(),
            )
        };
        assert_eq!(
            read,
            xattr.len() as isize,
            "{}",
            std::io::Error::last_os_error()
        );
        assert_eq!(&copied, xattr);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new\0日本語\n");
        assert!(save(&path, "bad", Some("original\n")).is_err());
        assert!(save(&path, "bad", None).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new\0日本語\n");
    }
    assert!(!std::fs::read_dir(root).unwrap().any(|p| {
        p.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".herdr-app-write")
    }));
}
