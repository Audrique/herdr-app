mod editor;
mod git;

use super::GitDependencyStore;
use std::path::Path;

#[test]
fn the_cache_uses_the_first_nonempty_absolute_user_directory() {
    let home = if cfg!(windows) { r"C:\home" } else { "/home" };
    let profile = if cfg!(windows) {
        r"C:\profiles"
    } else {
        "/profiles"
    };
    let store = |home: Option<&str>, profile: Option<&str>| {
        GitDependencyStore::for_user_with_environment(|variable| match variable {
            "HOME" => home.map(Into::into),
            "USERPROFILE" => profile.map(Into::into),
            _ => None,
        })
    };
    for (first, second, expected) in [
        (Some(home), None, home),
        (Some(home), Some(profile), home),
        (None, Some(profile), profile),
        (Some(""), Some(profile), profile),
    ] {
        assert_eq!(
            store(first, second).unwrap().root,
            Path::new(expected).join(".gpui-shell/cache/dependencies")
        );
    }
    for (first, second) in [(None, None), (Some(""), Some(""))] {
        let error = store(first, second).err().unwrap();
        assert!(
            error.to_string().contains("HOME or USERPROFILE"),
            "{error:#}"
        );
    }
    let error = store(Some("relative/home"), Some(profile))
        .err()
        .unwrap()
        .to_string();
    for detail in ["HOME", "absolute", "relative/home"] {
        assert!(error.contains(detail), "{error}");
    }
}
