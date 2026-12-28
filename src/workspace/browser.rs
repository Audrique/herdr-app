//! Discover installed browsers and their existing local profiles. Only the
//! launcher's explicit "Change" action enumerates other browsers' profiles.
use crate::platform::spawn::detached_command;
use serde::Deserialize;
use serde_json::{Value, json};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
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

// Only the desktop's own choice may supply a launcher file. Never execute
// text from a desktop file or a shared setting as a shell command.
fn desktop_file(name: &str) -> Option<PathBuf> {
    if !name.ends_with(".desktop") || name.contains('/') {
        return None;
    }
    let home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| super::os_home().join(".local/share"));
    let dirs = std::env::var_os("XDG_DATA_DIRS")
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    std::iter::once(home)
        .chain(std::env::split_paths(&dirs))
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("applications").join(name))
        .find(|file| file.is_file())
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
    Value::Array(items)
}

fn launch_command(
    browser: &Browser,
    program: impl AsRef<std::ffi::OsStr>,
    profile: Option<&str>,
    home: &Path,
    url: &str,
) -> Result<Command, &'static str> {
    let mut cmd = detached_command(program);
    if profile == Some("herdr") {
        let data = home.join("data/browser").join(browser.id);
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&data)
            .map_err(|_| "Cannot create the Herdr browser profile. Check app home permissions.")?;
        if browser.config.is_some() {
            let mut arg = std::ffi::OsString::from("--user-data-dir=");
            arg.push(data);
            cmd.arg(arg);
        } else {
            cmd.arg("--profile").arg(data);
        }
    } else if let Some(dir) = browser.config {
        if let Some(id) = existing_profile(&config_dir(dir), profile)? {
            cmd.arg(format!("--profile-directory={id}"));
        }
    } else if profile.is_some() {
        return Err(MISSING);
    }
    if browser.config.is_some() {
        cmd.args([
            "--no-first-run",
            "--no-default-browser-check",
            "--restore-last-session",
        ]);
    }
    if !url.is_empty() {
        cmd.arg(url);
    }
    Ok(cmd)
}

fn command(choice: Choice, url: &str, fallback: &str) -> Result<Command, &'static str> {
    if choice.browser.is_none() && choice.profile.is_some() {
        return Err(MISSING);
    }
    let (browser, program) = match choice
        .browser
        .as_deref()
        .or_else(|| (fallback != "system").then_some(fallback))
    {
        Some(id) => {
            let browser = BROWSERS.iter().find(|b| b.id == id).ok_or(CHOOSE)?;
            (browser, installed(browser).ok_or(CHOOSE)?)
        }
        None => {
            let desktop = default_browser();
            let known = desktop.as_deref().and_then(configured);
            if let Some((browser, program)) = known.zip(known.and_then(installed)) {
                (browser, program)
            } else {
                // A custom desktop entry or Flatpak can still use its usual profile.
                return if url.is_empty() {
                    let file = desktop.as_deref().and_then(desktop_file).ok_or(CHOOSE)?;
                    let mut cmd = detached_command("gio");
                    cmd.arg("launch").arg(file);
                    Ok(cmd)
                } else {
                    let mut cmd = detached_command("xdg-open");
                    cmd.arg(url);
                    Ok(cmd)
                };
            }
        }
    };
    launch_command(
        browser,
        program,
        choice.profile.as_deref(),
        &super::app_dir(),
        url,
    )
}

/// Only the window can supply a validated HTTP(S) target or an empty address.
pub fn start(value: Value, url: &str, fallback: &str) -> Result<std::process::Child, &'static str> {
    let choice = serde_json::from_value(value).map_err(|_| CHOOSE)?;
    command(choice, url, fallback)?
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| CHOOSE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_executables_can_be_selected() {
        for alias in ["google-chrome.desktop", "/usr/bin/google-chrome-stable"] {
            assert_eq!(configured(alias).unwrap().id, "chrome");
        }
        assert!(desktop_file("../attacker.desktop").is_none());
        assert!(desktop_file("/tmp/attacker.desktop").is_none());
        assert!(
            command(
                Choice {
                    browser: Some("/bin/sh".into()),
                    profile: None
                },
                "https://example.test/",
                "system"
            )
            .is_err()
        );
        assert!(command(Choice::default(), "", "unknown").is_err());
        for unknown in ["sh", "chrome;echo", "firefox --private", "xdg-open"] {
            assert!(configured(unknown).is_none());
        }
    }

    #[test]
    fn managed_launch_reuses_the_same_private_directory_without_debugging_or_a_shell() {
        let temp = crate::test_home();
        let home = temp.path().join("browser launch");
        let chrome = configured("google-chrome").unwrap();
        let data = home.join("data/browser/chrome");
        let url = "https://example.test/$(echo)?x=1&b=2";
        for target in ["", url] {
            let cmd =
                launch_command(chrome, "google-chrome", Some("herdr"), &home, target).unwrap();
            assert_eq!(cmd.get_program(), "google-chrome");
            let mut args = vec![
                format!("--user-data-dir={}", data.display()),
                "--no-first-run".into(),
                "--no-default-browser-check".into(),
                "--restore-last-session".into(),
            ];
            if !target.is_empty() {
                args.push(target.into());
            }
            assert_eq!(
                cmd.get_args()
                    .map(|a| a.to_str().unwrap())
                    .collect::<Vec<_>>(),
                args
            );
            assert_eq!(data.metadata().unwrap().permissions().mode() & 0o077, 0);
            if target.is_empty() {
                std::fs::write(data.join("saved"), "state").unwrap();
            }
            assert_eq!(
                std::fs::read_to_string(data.join("saved")).unwrap(),
                "state"
            );
        }
        let firefox = launch_command(
            configured("firefox").unwrap(),
            "firefox",
            Some("herdr"),
            &home,
            url,
        )
        .unwrap();
        assert_eq!(
            firefox.get_args().nth(1).unwrap(),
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
