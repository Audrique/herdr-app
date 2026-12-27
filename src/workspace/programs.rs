//! What runs in a terminal, as people see it: a name, an icon and a tile.
//! One table for every mod: `defaults/programs.json` (built in), with the
//! person's `programs.json` in the home folder on top (entry by entry). The
//! shipped icons are written to `icons/` in the home folder (the app's;
//! rewritten when they change). Mods read the result as `program` on
//! panes, agents and terminals.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;

const BUILT_IN: &str = include_str!("../../defaults/programs.json");
include!(concat!(env!("OUT_DIR"), "/default_icons.rs"));

#[derive(Deserialize, Default)]
struct Table {
    #[serde(default)]
    shells: Vec<String>,
    #[serde(default)]
    interpreters: Vec<String>,
    #[serde(default)]
    programs: BTreeMap<String, Entry>,
}

#[derive(Deserialize, Serialize, Default, Clone)]
struct Entry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// A path in the home folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    /// A one-color glyph, drawn in `color` (or the text color); else a picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tint: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    /// Other process names (or agents' 7501 app names) for this entry.
    #[serde(default, rename = "match", skip_serializing_if = "Vec::is_empty")]
    also: Vec<String>,
    /// How to start it, for an agent people can start from a menu (`knownAgents()`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    run: Vec<String>,
}

impl Entry {
    fn over(&mut self, mine: Entry) {
        self.name = mine.name.or(self.name.take());
        self.icon = mine.icon.or(self.icon.take());
        self.tint = mine.tint.or(self.tint);
        self.tile = mine.tile.or(self.tile.take());
        self.color = mine.color.or(self.color.take());
        if !mine.also.is_empty() {
            self.also = mine.also;
        }
        if !mine.run.is_empty() {
            self.run = mine.run;
        }
    }
}

/// The agents people pick most, first in menus; the rest follow by name.
const AGENTS_FIRST: &[&str] = &[
    "claude", "codex", "pi", "opencode", "cursor", "copilot", "amp", "gemini", "grok",
];

/// Every agent the table can start (entries with `run`), most picked first:
/// `{ key, name, icon, tint, tile, color, run }`.
pub fn startable() -> Vec<Value> {
    TABLE.with(|t| {
        let t = t.borrow();
        let mut keys: Vec<&String> = t
            .programs
            .iter()
            .filter(|(_, e)| !e.run.is_empty())
            .map(|(k, _)| k)
            .collect();
        keys.sort_by_key(|k| {
            (
                AGENTS_FIRST
                    .iter()
                    .position(|f| f == k)
                    .unwrap_or(AGENTS_FIRST.len()),
                k.to_string(),
            )
        });
        keys.into_iter()
            .map(|k| {
                let e = &t.programs[k];
                let mut v = shown(k, e, None, false, true);
                v["run"] = json!(e.run);
                v
            })
            .collect()
    })
}

thread_local! {
    static TABLE: RefCell<Table> = RefCell::new(serde_json::from_str(BUILT_IN).expect("defaults/programs.json"));
}

pub fn path() -> std::path::PathBuf {
    crate::workspace::app_dir().join("programs.json")
}

/// Writes the shipped icons into the home folder.
pub fn install_icons() {
    let dir = crate::workspace::app_dir().join("icons");
    let _ = std::fs::create_dir_all(&dir);
    for (name, bytes) in DEFAULT_ICONS {
        let file = dir.join(name);
        if std::fs::read(&file).ok().as_deref() != Some(*bytes) {
            let _ = herdr_storage::write_atomic(&file, bytes);
        }
    }
}

/// Reads the person's table on top of the built-in one. Err: what's wrong with their file.
pub fn load() -> Result<(), String> {
    let mut table: Table = serde_json::from_str(BUILT_IN).expect("defaults/programs.json");
    let result = match std::fs::read_to_string(path()) {
        Err(_) => Ok(()),
        Ok(text) => match serde_json::from_str::<Table>(&text) {
            Err(e) => Err(format!("programs.json: {e}")),
            Ok(mine) => {
                table.shells.extend(mine.shells);
                table.interpreters.extend(mine.interpreters);
                for (key, entry) in mine.programs {
                    table.programs.entry(key).or_default().over(entry);
                }
                Ok(())
            }
        },
    };
    TABLE.with(|t| *t.borrow_mut() = table);
    result
}

/// How a terminal shows: from the agent's own report (`app`), else the
/// program it runs (`argv`). `{ key, name, icon, tint, tile, color, shell, agent }`.
pub fn of(app: Option<&str>, argv: &[String]) -> Value {
    TABLE.with(|t| resolve(&t.borrow(), app, argv))
}

/// How the app calls an agent ("Kiro finished"), from its 7501 `app`: the
/// name `of` shows for it (the person's `programs.json` included), else the `app`.
pub fn name(app: &str) -> String {
    TABLE
        .with(|t| {
            find(&t.borrow(), app).map(|(key, e)| e.name.clone().unwrap_or_else(|| key.to_owned()))
        })
        .unwrap_or_else(|| app.to_owned())
}

pub(crate) fn executable_name(s: &str) -> &str {
    let s = s.rsplit(['/', '\\']).next().unwrap_or(s);
    let s = s.trim_start_matches('-');
    // Windows: `pwsh.exe` is `pwsh`.
    match s.len().checked_sub(4) {
        Some(i) if s.is_char_boundary(i) && s[i..].eq_ignore_ascii_case(".exe") => &s[..i],
        _ => s,
    }
}

/// PowerShell's single quotes, which include the curly ones.
const PS_QUOTES: [char; 5] = ['\'', '\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'];

/// `& 'prog' 'arg 1'`: a command for PowerShell's `-Command`, each word quoted.
pub fn powershell_line(cmd: &[String]) -> String {
    format!(
        "& {}",
        cmd.iter()
            .map(|w| powershell_quote(w))
            .collect::<Vec<_>>()
            .join(" ")
    )
}

pub(crate) fn powershell_quote(word: &str) -> String {
    let mut s = String::from("'");
    for ch in word.chars() {
        if PS_QUOTES.contains(&ch) {
            s.push(ch);
        }
        s.push(ch);
    }
    s + "'"
}

/// The words back from `powershell_line`.
fn powershell_words(line: &str) -> Option<Vec<String>> {
    let mut chars = line.strip_prefix("& ")?.chars().peekable();
    let mut words = Vec::new();
    while let Some(c) = chars.next() {
        if c == ' ' {
            continue;
        }
        if !PS_QUOTES.contains(&c) {
            return None;
        }
        let mut w = String::new();
        while let Some(ch) = chars.next() {
            if PS_QUOTES.contains(&ch) {
                if chars.peek().is_some_and(|n| PS_QUOTES.contains(n)) {
                    w.push(chars.next().unwrap_or(ch));
                    continue;
                }
                break;
            }
            w.push(ch);
        }
        words.push(w);
    }
    Some(words)
}

fn find<'a>(t: &'a Table, name: &str) -> Option<(&'a str, &'a Entry)> {
    let lower = name.to_lowercase();
    let by_key = t
        .programs
        .iter()
        .find(|(k, _)| k.as_str() == name || k.to_lowercase() == lower);
    let by_match = t.programs.iter().find(|(_, e)| {
        e.also
            .iter()
            .any(|a| a == name || a.to_lowercase() == lower)
    });
    // An explicit key wins — including a person's own `programs.json` entry —
    // except the generic `agent` fallback, which yields to a `match` (Cursor's
    // CLI process is named `agent`).
    match (by_key, by_match) {
        (Some((k, _)), Some((mk, me))) if k.as_str() == "agent" => Some((mk.as_str(), me)),
        (Some((k, e)), _) => Some((k.as_str(), e)),
        (None, Some((k, e))) => Some((k.as_str(), e)),
        (None, None) => None,
    }
}

fn resolve(t: &Table, app: Option<&str>, argv: &[String]) -> Value {
    if let Some(app) = app.filter(|a| !a.is_empty()) {
        return match find(t, app) {
            Some((key, e)) => shown(key, e, None, false, true),
            None => shown(
                "agent",
                t.programs.get("agent").unwrap_or(&Entry::default()),
                Some(app),
                false,
                true,
            ),
        };
    }
    // The app starts commands in the person's shell: `zsh -ic '"$@"; exec "$0" -i' zsh <cmd>...`,
    // or fish's `command $argv[2..]; exec $argv[1] -i`; on macOS both as login shells (`-lic`, `-li`).
    if argv.len() > 4
        && t.shells.iter().any(|s| s == executable_name(&argv[0]))
        && argv[1].starts_with('-')
        && argv[1].ends_with('c')
        && (argv[2].contains("\"$@\"")
            || matches!(
                argv[2].as_str(),
                "command $argv[2..]; exec $argv[1] -i" | "command $argv[2..]; exec $argv[1] -li"
            ))
    {
        return resolve(t, None, &argv[4..]);
    }
    // On Windows: `pwsh -NoExit -Command "& 'codex' ..."`.
    if argv.len() == 4
        && t.shells.iter().any(|s| s == executable_name(&argv[0]))
        && argv[1] == "-NoExit"
        && argv[2] == "-Command"
        && let Some(words) = powershell_words(&argv[3])
    {
        return resolve(t, None, &words);
    }
    let Some(first) = argv.first().map(|a| executable_name(a)) else {
        return shown(
            "shell",
            t.programs.get("shell").unwrap_or(&Entry::default()),
            None,
            true,
            false,
        );
    };
    // `node .../vite.js dev`, `npx vite`, `uv run pytest`: the program they run, when it's known.
    if t.interpreters.iter().any(|i| i == first) {
        for arg in argv[1..].iter().filter(|a| !a.starts_with('-')) {
            // A script's name without its extension (`vite.js`), never a module path (`http.server`).
            let name = executable_name(arg);
            let stem = [".js", ".mjs", ".cjs", ".ts", ".py", ".rb"]
                .iter()
                .find_map(|x| name.strip_suffix(x))
                .unwrap_or(name);
            if let Some((key, e)) =
                find(t, stem).filter(|(k, _)| !t.interpreters.iter().any(|i| i == k))
            {
                return shown(key, e, None, false, false);
            }
        }
    }
    if let Some((key, e)) = find(t, first) {
        return shown(key, e, None, false, false);
    }
    if t.shells.iter().any(|s| s == first) {
        return shown(
            "shell",
            t.programs.get("shell").unwrap_or(&Entry::default()),
            Some(first),
            true,
            false,
        );
    }
    let mut e = t.programs.get("program").cloned().unwrap_or_default();
    e.tile = Some(hash_color(first).into());
    e.color = Some("#ffffff".into());
    shown("program", &e, Some(first), false, false)
}

fn shown(key: &str, e: &Entry, name: Option<&str>, shell: bool, agent: bool) -> Value {
    json!({
        "key": key,
        "name": name.map(str::to_owned).or_else(|| e.name.clone()).unwrap_or_else(|| key.to_owned()),
        "icon": e.icon,
        "tint": e.tint.unwrap_or(true),
        "tile": e.tile,
        "color": e.color,
        "shell": shell,
        "agent": agent,
    })
}

/// A color for a program nobody listed, the same every time.
fn hash_color(s: &str) -> &'static str {
    const PALETTE: [&str; 8] = [
        "#6d5bd0", "#2f80ed", "#0f9d8a", "#d9822b", "#c2417d", "#3a7d44", "#8a5a44", "#4e5d94",
    ];
    let h = s
        .bytes()
        .fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    PALETTE[(h % PALETTE.len() as u32) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t() -> Table {
        serde_json::from_str(BUILT_IN).unwrap()
    }
    fn key(app: Option<&str>, argv: &[&str]) -> String {
        let argv: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
        resolve(&t(), app, &argv)["key"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn powershell_words_survive_quotes() {
        let words: Vec<String> = ["pi", "it's \u{2019}fine\u{2019}", "", "a  b"]
            .map(String::from)
            .to_vec();
        let line = powershell_line(&words);
        assert_eq!(
            line,
            "& 'pi' 'it''s \u{2019}\u{2019}fine\u{2019}\u{2019}' '' 'a  b'"
        );
        assert_eq!(powershell_words(&line), Some(words));
    }

    #[test]
    fn agents_shells_tools_and_what_interpreters_run() {
        assert_eq!(key(Some("claude-code"), &["/bin/zsh"]), "claude");
        assert_eq!(key(Some("grok-build"), &["/bin/zsh"]), "grok");
        assert_eq!(key(Some("dsh-tui"), &["/bin/zsh"]), "dsh-tui");
        assert_eq!(key(None, &["dsh-tui"]), "dsh-tui");
        assert_eq!(key(Some("goose"), &["/bin/zsh"]), "goose");
        assert_eq!(key(None, &["goose"]), "goose");
        assert_eq!(key(None, &["agent"]), "cursor");
        assert_eq!(key(Some("agent"), &[]), "cursor");
        assert_eq!(key(Some("cursor-agent"), &[]), "cursor");
        assert_eq!(key(Some("newagent"), &[]), "agent");
        assert!(
            startable()
                .iter()
                .any(|a| a["key"] == "cursor" && a["run"] == json!(["agent"]))
        );
        // A person's own key still beats a built-in `match` (python matches python3).
        let mut personal = t();
        personal.programs.insert(
            "python3".into(),
            Entry {
                name: Some("Project Python".into()),
                ..Entry::default()
            },
        );
        assert_eq!(
            resolve(&personal, None, &["python3".into()])["key"],
            "python3"
        );
        assert_eq!(
            resolve(&personal, None, &["python3".into()])["name"],
            "Project Python"
        );
        assert_eq!(key(None, &["/bin/zsh"]), "shell");
        assert_eq!(key(None, &["-zsh"]), "shell");
        assert_eq!(key(None, &["nvim", "x.rs"]), "nvim");
        assert_eq!(key(None, &["vi"]), "vim");
        assert_eq!(
            key(None, &["node", "/x/node_modules/.bin/vite", "dev"]),
            "vite"
        );
        assert_eq!(key(None, &["npx", "vitest"]), "vitest");
        assert_eq!(key(None, &["node", "server.js"]), "node");
        assert_eq!(
            key(None, &["python3", "-m", "http.server", "8799"]),
            "python"
        );
        assert_eq!(key(None, &["uv", "run", "pytest"]), "pytest");
        assert_eq!(key(None, &["mytool"]), "program");
        assert_eq!(
            key(
                None,
                &[
                    "/bin/zsh",
                    "-ic",
                    "\"$@\"; exec \"$0\" -i",
                    "/bin/zsh",
                    "vi",
                    "x"
                ]
            ),
            "vim"
        );
        assert_eq!(
            key(
                None,
                &[
                    "/usr/bin/fish",
                    "-ic",
                    "command $argv[2..]; exec $argv[1] -i",
                    "/usr/bin/fish",
                    "vi",
                    "x"
                ]
            ),
            "vim"
        );
        // macOS starts agents from a login shell (`-lic`, then `exec fish -li`).
        assert_eq!(
            key(
                None,
                &[
                    "/bin/zsh",
                    "-lic",
                    "\"$@\"; exec \"$0\" -li",
                    "/bin/zsh",
                    "cursor-agent"
                ]
            ),
            "cursor"
        );
        assert_eq!(
            key(
                None,
                &[
                    "/opt/homebrew/bin/fish",
                    "-lic",
                    "command $argv[2..]; exec $argv[1] -li",
                    "/opt/homebrew/bin/fish",
                    "cursor-agent"
                ]
            ),
            "cursor"
        );
        let line = powershell_line(&["codex".into(), "fix it".into()]);
        assert_eq!(
            key(None, &["pwsh.exe", "-NoExit", "-Command", &line]),
            "codex"
        );
        assert_eq!(
            key(
                None,
                &[
                    r"C:\Program Files\PowerShell\7\pwsh.exe",
                    "-NoExit",
                    "-Command",
                    &line
                ]
            ),
            "codex"
        );
        assert_eq!(
            key(None, &[r"C:\Program Files\PowerShell\7\pwsh.exe"]),
            "shell"
        );
        assert_eq!(key(None, &[r"C:\Windows\powershell.exe"]), "shell");
    }

    #[test]
    fn every_entry_has_its_icon() {
        for (k, e) in t().programs {
            let icon = e.icon.unwrap_or_else(|| panic!("{k} has no icon"));
            let file = icon.strip_prefix("icons/").unwrap();
            assert!(
                DEFAULT_ICONS.iter().any(|(n, _)| *n == file),
                "{k}: {icon} not shipped"
            );
        }
    }
}
