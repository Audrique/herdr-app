//! Create settings once and preserve unrelated keys when editing a live file.
use super::{Person, ZOOM_MAX, ZOOM_MIN};
use serde::Deserialize;
use std::path::Path;
pub fn path() -> std::path::PathBuf {
    crate::workspace::app_dir().join("settings.json")
}

// Display discovery may race another copy of Desktop or an editor. The first
// creator wins, including when a symlink points at a still-missing file.
pub fn create_defaults(path: &Path, zoom: f32) -> Result<(), String> {
    let target = herdr_storage::resolve_target(path).map_err(|error| error.to_string())?;
    let person = Person {
        zoom,
        ..Default::default()
    };
    let text = serde_json::to_string_pretty(&person).map_err(|error| error.to_string())? + "\n";
    crate::workspace::text::write(&target, &text, None)
}

pub fn load_person() -> Result<Person, String> {
    let p = path();
    if !p.exists() {
        let _ = create_defaults(&p, Person::default().zoom);
    }
    let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
    parse_person(&text)
}

#[derive(Default, Deserialize)]
pub struct ConnectionChoices {
    pub wsl: Option<String>,
    pub core: Option<String>,
}

pub fn load_connection_choices() -> Result<ConnectionChoices, String> {
    let text = std::fs::read_to_string(path()).map_err(|e| e.to_string())?;
    parse_connection_choices(&text)
}

fn parse_connection_choices(text: &str) -> Result<ConnectionChoices, String> {
    let mut choices: ConnectionChoices = serde_json::from_str(text).map_err(|e| e.to_string())?;
    choices.wsl = normalize_wsl(choices.wsl);
    Ok(choices)
}

fn normalize_wsl(wsl: Option<String>) -> Option<String> {
    wsl.map(|d| d.trim().to_owned()).filter(|d| !d.is_empty())
}

pub(super) fn parse_person(text: &str) -> Result<Person, String> {
    let mut person: Person = serde_json::from_str(text).map_err(|e| e.to_string())?;
    person.wsl = normalize_wsl(person.wsl);
    if !(ZOOM_MIN..=ZOOM_MAX).contains(&person.zoom) {
        return Err(format!(
            "zoom {} is outside {ZOOM_MIN}..{ZOOM_MAX}",
            person.zoom
        ));
    }
    Ok(person)
}

pub fn clear_wsl() -> std::io::Result<()> {
    edit_person_file(&path(), |previous| {
        let Some(previous) = previous else {
            return Ok(None);
        };
        let mut raw: serde_json::Map<String, serde_json::Value> = serde_json::from_str(previous)?;
        if raw.remove("wsl").is_none() {
            return Ok(None);
        }
        Ok(Some(serde_json::to_string_pretty(&raw)? + "\n"))
    })
}

pub fn remember_core(core: &str) -> std::io::Result<()> {
    edit_person_file(&path(), |previous| {
        let mut raw = validated_person_map(previous.unwrap_or("{}"))?;
        raw.insert("core".into(), core.into());
        Ok(Some(serde_json::to_string_pretty(&raw)? + "\n"))
    })
}

fn validated_person_map(text: &str) -> std::io::Result<serde_json::Map<String, serde_json::Value>> {
    parse_person(text).map_err(std::io::Error::other)?;
    Ok(serde_json::from_str(text)?)
}

pub fn saved_layout_names(home: &std::path::Path) -> Option<std::collections::BTreeSet<String>> {
    let text = crate::workspace::text::read(&home.join("settings.json")).ok()??;
    let settings = validated_person_map(&text).ok()?;
    Some(
        settings
            .get("layouts")
            .and_then(serde_json::Value::as_object)
            .into_iter()
            .flat_map(|layouts| layouts.keys().cloned())
            .collect(),
    )
}

// Keep a rescued layout's settings alongside its saved local edits.
pub fn copy_layout_options(home: &std::path::Path, from: &str, to: &str) -> std::io::Result<()> {
    edit_person_file(&home.join("settings.json"), |previous| {
        let Some(previous) = previous else {
            return Ok(None);
        };
        let mut raw = validated_person_map(previous)?;
        let Some(layouts) = raw
            .get_mut("layouts")
            .and_then(serde_json::Value::as_object_mut)
        else {
            return Ok(None);
        };
        if layouts.contains_key(to) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!("{to:?} already has layout options in settings.json"),
            ));
        }
        let Some(options) = layouts.get(from).and_then(serde_json::Value::as_object) else {
            return Ok(None);
        };
        layouts.insert(to.into(), serde_json::Value::Object(options.clone()));
        Ok(Some(serde_json::to_string_pretty(&raw)? + "\n"))
    })
}

fn edit_person_file(
    path: &std::path::Path,
    mut edit: impl FnMut(Option<&str>) -> std::io::Result<Option<String>>,
) -> std::io::Result<()> {
    let mut result = Ok(());
    for _ in 0..3 {
        let previous = crate::workspace::text::read(path).map_err(std::io::Error::other)?;
        let Some(text) = edit(previous.as_deref())? else {
            return Ok(());
        };
        result = crate::workspace::text::write(path, &text, previous.as_deref())
            .map_err(std::io::Error::other);
        if result.is_ok() {
            break;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retrying_a_settings_edit_preserves_an_intervening_change() {
        let scratch = crate::test_home();
        let root = scratch.path();
        let path = root.join("settings.json");
        std::fs::write(&path, r#"{"zoom":1}"#).unwrap();
        let attempts = std::cell::Cell::new(0);
        edit_person_file(&path, |raw| {
            let mut settings: serde_json::Value = serde_json::from_str(raw.unwrap()).unwrap();
            if attempts.replace(attempts.get() + 1) == 0 {
                std::fs::write(&path, r#"{"zoom":1,"keep":"external edit"}"#).unwrap();
            }
            settings["zoom"] = serde_json::json!(1.5);
            Ok(Some(settings.to_string()))
        })
        .unwrap();
        assert_eq!(attempts.get(), 2);
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            saved,
            serde_json::json!({"zoom":1.5,"keep":"external edit"})
        );
    }

    #[test]
    fn first_launch_scale_leaves_settings_created_during_startup_alone() {
        let dir = crate::test_home();
        let path = dir.path().join("settings.json");
        create_defaults(&path, 1.5).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(parse_person(&text).unwrap().zoom, 1.5);
        for existing in [
            r#"{"font":"configured","zoom":1.2,"my_mod":true,"layouts":{"work":{}}}"#,
            "{",
            "null",
            "[]",
            r#"{"zoom":"big"}"#,
        ] {
            std::fs::write(&path, existing).unwrap();
            assert!(create_defaults(&path, 1.5).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), existing);
        }
    }
    #[test]
    fn invalid_zoom_keeps_connection_choices() {
        let settings = r#"{"wsl":" Ubuntu ","core":"/opt/herdr/hc","zoom":4}"#;
        assert!(
            super::parse_person(settings)
                .unwrap_err()
                .contains("zoom 4")
        );
        let choices = super::parse_connection_choices(settings).unwrap();
        assert_eq!(choices.wsl.as_deref(), Some("Ubuntu"));
        assert_eq!(choices.core.as_deref(), Some("/opt/herdr/hc"));
    }
}
