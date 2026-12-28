//! Discover installed browsers and their existing local profiles. Only the
//! profile picker enumerates other browsers. Never pass a browser command or
//! a profile path supplied by a mod to the window helper.
use crate::platform::spawn::detached_command;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Choice {
    browser: Option<String>,
    profile: Option<String>,
}

struct Browser {
    id: &'static str,
    name: &'static str,
    programs: &'static [&'static str],
    // Relative to the Chromium config root. Firefox uses --profile instead.
    config: Option<&'static str>,
}

const BROWSERS: &[Browser] = &[
    Browser {
        id: "chrome",
        name: "Google Chrome",
        programs: &["google-chrome", "google-chrome-stable"],
        config: Some("google-chrome"),
    },
    Browser {
        id: "chromium",
        name: "Chromium",
        programs: &["chromium", "chromium-browser"],
        config: Some("chromium"),
    },
    Browser {
        id: "brave",
        name: "Brave",
        programs: &["brave", "brave-browser", "brave-browser-stable"],
        config: Some("BraveSoftware/Brave-Browser"),
    },
    Browser {
        id: "edge",
        name: "Microsoft Edge",
        programs: &["microsoft-edge", "microsoft-edge-stable"],
        config: Some("microsoft-edge"),
    },
    Browser {
        id: "vivaldi",
        name: "Vivaldi",
        programs: &["vivaldi", "vivaldi-stable"],
        config: Some("vivaldi"),
    },
    Browser {
        id: "firefox",
        name: "Firefox",
        programs: &["firefox"],
        config: None,
    },
];

const CHOOSE: &str = "Choose an installed browser and profile in Browser.";
const MISSING: &str = "Profile unavailable. Choose a profile again in Browser.";

fn installed(browser: &Browser) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| browser.programs.iter().map(move |name| dir.join(name)))
        .find(|path| {
            path.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

fn configured(value: &str) -> Option<&'static Browser> {
    let name = Path::new(value.trim()).file_name()?.to_str()?;
    let name = name.strip_suffix(".desktop").unwrap_or(name);
    BROWSERS.iter().find(|b| b.programs.contains(&name))
}

fn default_browser() -> Option<String> {
    if let Ok(value) = std::env::var("BROWSER")
        && configured(&value).is_some()
    {
        return Some(value);
    }
    for (tool, args) in [
        ("xdg-settings", &["get", "default-web-browser"][..]),
        (
            "xdg-mime",
            &["query", "default", "x-scheme-handler/https"][..],
        ),
    ] {
        let mut cmd = detached_command(tool);
        cmd.args(args).current_dir("/");
        if let Ok(result) = herdr_shell::capture_host_output(&mut cmd, Duration::from_secs(2))
            && result.status.success()
            && let Ok(desktop) = String::from_utf8(result.stdout)
            && !desktop.trim().is_empty()
        {
            return Some(desktop.trim().to_owned());
        }
    }
    None
}

fn config_dir(dir: &str) -> PathBuf {
    let absolute = |key| {
        std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    absolute("CHROME_USER_DATA_DIR").unwrap_or_else(|| {
        absolute("CHROME_CONFIG_HOME")
            .or_else(|| absolute("XDG_CONFIG_HOME"))
            .unwrap_or_else(|| super::os_home().join(".config"))
            .join(dir)
    })
}

// Expose only labels and standard profile directory IDs. Never use a profile
// path supplied by a mod, or invent an empty copy of a missing personal profile.
fn profiles(root: &Path) -> Vec<(String, String)> {
    let Some(state) = super::text::read(&root.join("Local State"))
        .ok()
        .flatten()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
    else {
        return vec![];
    };
    let mut entries: Vec<_> = state
        .pointer("/profile/info_cache")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(id, _)| {
            id.as_str() == "Default"
                || id
                    .strip_prefix("Profile ")
                    .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
        })
        .filter(|(id, _)| root.join(id).is_dir())
        .map(|(id, entry)| {
            (
                id.clone(),
                entry["name"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(id)
                    .to_owned(),
            )
        })
        .collect();
    // Chrome's own last-used profile bypasses the profile picker. Pinning
    // a specific directory overrides this even if Chrome changes last_used.
    if let Some(last) = state.pointer("/profile/last_used").and_then(Value::as_str) {
        entries.sort_by_key(|(id, _)| id != last);
    }
    entries
}

fn existing_profile(root: &Path, pinned: Option<&str>) -> Result<Option<String>, &'static str> {
    let profiles = profiles(root);
    match pinned {
        None => Ok(profiles.into_iter().next().map(|(id, _)| id)),
        Some(id) if profiles.iter().any(|(key, _)| key == id) => Ok(Some(id.into())),
        Some(_) => Err(MISSING),
    }
}

pub fn choices() -> Value {
    let mut items = vec![json!({"title":"Configured browser", "detail":"Current profile"})];
    for browser in BROWSERS.iter().filter(|b| installed(b).is_some()) {
        items.push(json!({"browser":browser.id, "title":browser.name, "detail":"Current profile"}));
        if let Some(dir) = browser.config {
            for (id, name) in profiles(&config_dir(dir)) {
                items.push(json!({"browser":browser.id, "profile":id, "title":browser.name, "detail":format!("{name} · {id}")}));
            }
        }
        items.push(json!({"browser":browser.id, "profile":"herdr", "title":browser.name, "detail":"Separate Herdr profile"}));
    }
    items.push(json!({"browser":"webkit", "title":"WebKit", "detail":"Herdr profile"}));
    Value::Array(items)
}

/// Trusted arguments for a new, individually identified X11 window. The
/// destination is supplied only once the panel owns the new window.
#[derive(Serialize, Debug)]
pub struct Launch {
    program: PathBuf,
    args: Vec<String>,
    chromium: bool,
}

fn launch(
    browser: &Browser,
    program: PathBuf,
    profile: Option<&str>,
    home: &Path,
) -> Result<Launch, &'static str> {
    let mut args = Vec::new();
    if profile == Some("herdr") {
        let data = home.join("data/browser").join(browser.id);
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&data)
            .map_err(|_| "Cannot create the Herdr browser profile. Check app home permissions.")?;
        let data = data.to_str().ok_or(MISSING)?;
        if browser.config.is_some() {
            args.push(format!("--user-data-dir={data}"));
        } else {
            args.extend(["--profile".to_string(), data.to_string()]);
        }
    } else if let Some(dir) = browser.config {
        if let Some(id) = existing_profile(&config_dir(dir), profile)? {
            args.push(format!("--profile-directory={id}"));
        }
    } else if profile.is_some() {
        return Err(MISSING);
    }
    let chromium = browser.config.is_some();
    if chromium {
        args.extend(
            [
                "--no-first-run",
                "--no-default-browser-check",
                "--ozone-platform=x11",
            ]
            .map(String::from),
        );
    }
    args.push("--new-window".into());
    Ok(Launch {
        program,
        args,
        chromium,
    })
}

/// A desktop entry that we cannot identify cannot safely supply an embedded
/// window. In particular xdg-open could navigate an unrelated existing tab.
pub fn resolve(value: Value, fallback: &str) -> Result<Launch, &'static str> {
    let choice: Choice = serde_json::from_value(value).map_err(|_| CHOOSE)?;
    if choice.browser.is_none() && choice.profile.is_some() {
        return Err(MISSING);
    }
    let browser = match choice.browser.as_deref().unwrap_or(fallback) {
        "system" => default_browser().as_deref().and_then(configured),
        id => BROWSERS.iter().find(|b| b.id == id),
    }
    .ok_or(CHOOSE)?;
    launch(
        browser,
        installed(browser).ok_or(CHOOSE)?,
        choice.profile.as_deref(),
        &super::app_dir(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_executables_can_be_selected() {
        for alias in ["google-chrome.desktop", "/usr/bin/google-chrome-stable"] {
            assert_eq!(configured(alias).unwrap().id, "chrome");
        }
        assert!(resolve(json!({"browser":"/bin/sh"}), "system").is_err());
        assert!(resolve(json!({}), "unknown").is_err());
        assert!(resolve(json!({"profile":"Profile 2"}), "system").is_err());
        for unknown in ["sh", "chrome;echo", "firefox --private", "xdg-open"] {
            assert!(configured(unknown).is_none());
        }
    }

    #[test]
    fn panel_uses_a_new_window_and_reuses_the_same_private_directory_without_debugging() {
        let temp = crate::test_home();
        let home = temp.path().join("browser launch");
        let chrome = configured("google-chrome").unwrap();
        let data = home.join("data/browser/chrome");
        for first in [true, false] {
            let cmd = launch(chrome, "google-chrome".into(), Some("herdr"), &home).unwrap();
            assert!(cmd.chromium);
            assert_eq!(
                cmd.args,
                [
                    format!("--user-data-dir={}", data.display()),
                    "--no-first-run".into(),
                    "--no-default-browser-check".into(),
                    "--ozone-platform=x11".into(),
                    "--new-window".into(),
                ]
            );
            assert_eq!(data.metadata().unwrap().permissions().mode() & 0o077, 0);
            if first {
                std::fs::write(data.join("saved"), "state").unwrap();
            }
            assert_eq!(
                std::fs::read_to_string(data.join("saved")).unwrap(),
                "state"
            );
        }
        let firefox = launch(
            configured("firefox").unwrap(),
            "firefox".into(),
            None,
            &home,
        )
        .unwrap();
        assert!(!firefox.chromium);
        assert_eq!(firefox.args, ["--new-window"]);
        let separate = launch(
            configured("firefox").unwrap(),
            "firefox".into(),
            Some("herdr"),
            &home,
        )
        .unwrap();
        assert_eq!(
            Path::new(&separate.args[1]),
            home.join("data/browser/firefox")
        );
    }

    #[test]
    fn only_present_profile_directories_appear_in_the_picker() {
        let temp = crate::test_home();
        let root = temp.path().join("browser choices");
        for dir in ["Default", "Profile 4", "Guest Profile"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let state = json!({"profile":{"last_used":"Profile 4","info_cache":{"Default":{"name":"Personal"},"Profile 4":{"name":"Work","user_name":"private"},"Profile 5":{},"Guest Profile":{},"..":{},"Profile 4/..":{}}}});
        std::fs::write(root.join("Local State"), state.to_string()).unwrap();
        assert_eq!(
            profiles(&root),
            [
                ("Profile 4".into(), "Work".into()),
                ("Default".into(), "Personal".into())
            ]
        );
        assert_eq!(
            existing_profile(&root, None).unwrap().as_deref(),
            Some("Profile 4")
        );
        assert_eq!(
            existing_profile(&root, Some("Default")).unwrap().as_deref(),
            Some("Default")
        );
        assert_eq!(existing_profile(&root, Some("Profile 5")), Err(MISSING));
        assert_eq!(existing_profile(&root, Some("..")), Err(MISSING));
    }
}
