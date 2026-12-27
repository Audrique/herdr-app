//! Handle terminal requests before Desktop takes ownership of a display.
mod mods;

use super::control;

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
  herdr-app types <mod folder>     write editor declarations for a mod
  herdr-app --skill                Agent Skill: driving the window, and where hc fits
  herdr-app --version

The terminals run in herdr-core (`hc`), which keeps them alive when the
window closes. `hc --help`: start, read, wait on and talk to terminals and
agents. The app shows them and arranges them in spaces and tabs.

Home: ~/.config/herdr-app (HERDR_APP_HOME picks another).
";

/// A bare launch with no existing window continues into Desktop startup.
pub(crate) fn run(args: &[String]) -> Option<i32> {
    if matches!(args.get(1).map(String::as_str), Some("check" | "types")) {
        return Some(mods::run(&args[1..]));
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
        Some("--skill") => print!("{}", include_str!("../../SKILL.md")),
        Some("-V" | "--version" | "version") => {
            version();
        }
        Some(other) => {
            eprint!("herdr-app: unknown argument {other:?}\n\n{HELP}");
            return Some(2);
        }
    }

    Some(0)
}

fn version() {
    println!("herdr-app {}", env!("CARGO_PKG_VERSION"));
}
