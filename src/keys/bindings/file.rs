use crate::workspace::text;
use std::path::Path;

/// Only terminal editing, clipboard and find are installed in keys.json.
/// The managed Whistle anchor adds its mode switch in the main layout.
#[cfg(not(target_os = "macos"))]
pub const DEFAULTS: &str = include_str!("../../../defaults/keys.json");
#[cfg(target_os = "macos")]
pub const DEFAULTS: &str = include_str!("../../../defaults/keys.macos.json");

// Exact originals from release tags, deduplicated across v0.1.4–v0.1.20.
// Keep these when defaults change: only untouched shipped files may migrate.
#[cfg(any(not(target_os = "macos"), test))]
const SHIPPED_KEYS: &[&str] = &[
    include_str!("../shipped/v0.1.4-keys.json"),
    include_str!("../shipped/v0.1.5-keys.json"),
    include_str!("../shipped/v0.1.12-keys.json"),
    include_str!("../shipped/v0.1.20-keys.json"),
    #[cfg(target_os = "linux")]
    include_str!("../shipped/desktop-linux-keys.json"),
    #[cfg(target_os = "linux")]
    include_str!("../shipped/desktop-whistle-keys.json"),
];
#[cfg(any(target_os = "macos", test))]
const SHIPPED_MACOS_KEYS: &[&str] = &[
    include_str!("../shipped/v0.1.4-keys.macos.json"),
    include_str!("../shipped/v0.1.5-keys.macos.json"),
    include_str!("../shipped/v0.1.15-keys.macos.json"),
    include_str!("../shipped/desktop-keys.macos.json"),
];

pub fn path() -> std::path::PathBuf {
    crate::workspace::app_dir().join("keys.json")
}

pub(in crate::keys) fn read() -> Result<String, String> {
    #[cfg(not(target_os = "macos"))]
    let originals = SHIPPED_KEYS;
    #[cfg(target_os = "macos")]
    let originals = SHIPPED_MACOS_KEYS;

    load_text(&path(), DEFAULTS, originals)
}

fn load_text(path: &Path, defaults: &str, originals: &[&str]) -> Result<String, String> {
    let target = herdr_storage::resolve_target(path).map_err(|error| error.to_string())?;
    match text::read(&target)? {
        Some(text) if text == defaults || !originals.contains(&text.as_str()) => Ok(text),
        current => {
            text::write(&target, defaults, current.as_deref())?;
            Ok(defaults.to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn upgrading_the_shipped_file_leaves_a_hard_linked_backup_unchanged() {
        let scratch = crate::test_home();
        let path = scratch.path().join("keys.json");
        let backup = path.with_extension("backup");
        std::fs::write(&path, "old").unwrap();
        std::fs::hard_link(&path, &backup).unwrap();
        assert_eq!(super::load_text(&path, "new", &["old"]).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(backup).unwrap(), "old");
    }

    #[test]
    fn only_byte_identical_shipped_keys_are_upgraded() {
        let scratch = crate::test_home();
        let dir = scratch.path();
        let path = dir.join("keys.json");
        for (defaults, originals) in [
            (
                include_str!("../../../defaults/keys.json"),
                super::SHIPPED_KEYS,
            ),
            (
                include_str!("../../../defaults/keys.macos.json"),
                super::SHIPPED_MACOS_KEYS,
            ),
        ] {
            for original in originals {
                std::fs::write(&path, original).unwrap();
                assert_eq!(
                    super::load_text(&path, defaults, originals).unwrap(),
                    defaults
                );
                assert_eq!(std::fs::read_to_string(&path).unwrap(), defaults);

                // Even a whitespace-only edit is personal, not an untouched original.
                for edited in [
                    format!("{original}\n"),
                    original.replace("tab.new", "pane.zoom"),
                ] {
                    std::fs::write(&path, &edited).unwrap();
                    assert_eq!(
                        super::load_text(&path, defaults, originals).unwrap(),
                        edited
                    );
                    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
                }
            }
            std::fs::write(&path, defaults).unwrap();
            assert_eq!(
                super::load_text(&path, defaults, originals).unwrap(),
                defaults
            );
            std::fs::remove_file(&path).unwrap();
            assert_eq!(
                super::load_text(&path, defaults, originals).unwrap(),
                defaults
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), defaults);
        }
    }
}
