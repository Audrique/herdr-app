//! Handle terminal requests before Desktop takes ownership of a display.
use super::control;
use crate::{core::executable, mods, platform::wsl, workspace::settings};

const HELP: &str = "\
herdr-app: the Herdr desktop app. With no arguments it opens the window.

Usage:
  herdr-app                        open the window
  herdr-app ls                     spaces, their tabs and terminals, in the open window
  herdr-app do <command> [args]    run a command: --name api --argv '[\"pi\"]', or one JSON object
  herdr-app commands               every command, its arguments, what it does
  herdr-app status                 what the window shows, and any errors
  herdr-app shot [file.png]        save the current window frame (default: herdr-shot.png)
  herdr-app check <mod folder>     load a mod once and report what's wrong
  herdr-app --skill                Agent Skill: driving the window, and where hc fits
  herdr-app --version

The terminals run in herdr-core (`hc`), which keeps them alive when the
window closes. `hc --help`: start, read, wait on and talk to terminals and
agents. The app shows them and arranges them in spaces and tabs.

Home: ~/.config/herdr-app (HERDR_APP_HOME picks another).
";

fn link_check_path(args: &[String]) -> Option<&std::path::Path> {
    let mut paths = args
        .iter()
        .filter(|arg| !matches!(arg.as_str(), "--print-spec" | "--watch" | "--dev"));
    let path = paths.next()?;
    (!path.starts_with('-') && paths.next().is_none()).then(|| std::path::Path::new(path))
}

fn prepare_wsl_check() -> Result<(), String> {
    if !cfg!(windows) || !settings::path().try_exists().map_err(|e| e.to_string())? {
        return Ok(());
    }
    let Ok(choices) = settings::load_connection_choices() else {
        return Ok(());
    };
    wsl::init(choices.wsl);
    if let Some(distro) = wsl::active() {
        // A check runs real mod operations. Never fall back to an unvalidated `hc`.
        let bin = executable::find(choices.core.as_deref())?.ok_or_else(|| format!("No guest herdr-core found in WSL ({distro}); install it in Setup before checking mods."))?;
        executable::use_core(bin);
    }
    Ok(())
}

/// A bare launch with no existing window continues into Desktop startup.
pub(crate) fn run(args: &[String]) -> Option<i32> {
    if matches!(args.get(1).map(String::as_str), Some("check" | "types")) {
        if args[1] == "check"
            && let Err(error) = prepare_wsl_check()
        {
            eprintln!("herdr-app check: {error}");
            return Some(1);
        }
        mods::install_check_policy();
        if args[1] == "check"
            && let Some(path) = link_check_path(&args[2..])
        {
            let dir = if path.is_file() {
                path.parent().unwrap_or(path)
            } else {
                path
            };
            match mods::check_link_mod(dir) {
                Ok(true) if dir.join("link.js").is_file() && !dir.join("main.js").is_file() => {
                    println!("check passed: {}", dir.display());
                    return Some(0);
                }
                Ok(_) => {}
                Err(error) => {
                    eprintln!("herdr-app check: {error:#}");
                    return Some(1);
                }
            }
        }
        herdr_shell::host::main_with_components(herdr_shell::FrozenComponentRegistry::default());
        return Some(0);
    }
    if matches!(
        args.get(1).map(String::as_str),
        Some("do" | "status" | "ls" | "commands" | "shot")
    ) {
        return Some(control::client(&args[1..]));
    }
    // Anything else from a shell answers in the shell; only a bare launch opens the window.
    match args.get(1).map(String::as_str) {
        // Already open on this home: that window comes to the front.
        None if control::raise_running() => return Some(0),
        None => return None,
        Some("-h" | "--help" | "help") => print!("{HELP}"),
        Some("--skill") => print!("{}", include_str!("../SKILL.md")),
        Some("-V" | "--version" | "version") => {
            println!("herdr-app {}", env!("CARGO_PKG_VERSION"));
        }
        Some(other) => {
            eprint!("herdr-app: unknown argument {other:?}\n\n{HELP}");
            return Some(2);
        }
    }

    Some(0)
}
