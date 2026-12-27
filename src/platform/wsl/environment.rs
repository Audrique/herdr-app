//! Probe the active distro once. A failed launch can retry after a short
//! backoff. Successful probes supply the login shell, HOME and PATH together.
use super::{
    active, guest_path, host_command,
    process::{WSL_TIMEOUT, decode_output, require_success, run},
};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static ENV: Mutex<EnvState> = Mutex::new(EnvState::Cold);
const ENV_BACKOFF: Duration = Duration::from_secs(5);
static EXTRA_PATH: Mutex<Option<String>> = Mutex::new(None);
struct Env {
    home: PathBuf,
    shell: String,
    path: String,
}

enum EnvState {
    Cold,
    Retry { at: Instant, error: String },
    Ready(Arc<Env>),
}

impl EnvState {
    fn get(
        &mut self,
        now: Instant,
        probe: impl FnOnce() -> Result<Env, String>,
    ) -> Result<Arc<Env>, String> {
        match self {
            Self::Ready(value) => return Ok(value.clone()),
            Self::Retry { at, error } if now.saturating_duration_since(*at) < ENV_BACKOFF => {
                return Err(error.clone());
            }
            _ => {}
        }
        let result = probe().map(Arc::new);
        *self = match &result {
            Ok(env) => Self::Ready(env.clone()),
            Err(error) => Self::Retry {
                at: Instant::now(),
                error: error.clone(),
            },
        };
        result
    }
}

/// Prepends `dir` to the WSL `PATH` used by [`command`].
pub fn prepend_path(dir: &Path) {
    if active().is_none() {
        return;
    }
    let dir = dir.to_string_lossy().into_owned();
    if !dir.is_empty() {
        *EXTRA_PATH.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir);
    }
}

fn environment() -> Result<Arc<Env>, String> {
    let distro = active().ok_or("WSL is not active")?;
    ENV.lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(Instant::now(), || query_env(distro))
}

fn query_env(distro: &str) -> Result<Env, String> {
    let script = r#"s=${SHELL:-/bin/sh}; printf '%s\n%s\n' "$HOME" "$s"; "$s" -lic 'printf "\nherdr-path:%s\n" "$PATH"' 2>/dev/null || "$s" -lc 'printf "\nherdr-path:%s\n" "$PATH"' 2>/dev/null || printf '\nherdr-path:%s\n' "$PATH""#;
    let mut command = host_command();
    command.args(["-d", distro, "--cd", "~", "-e", "sh", "-c", script]);
    let out = run(command, WSL_TIMEOUT)?;
    require_success(&out, &format!("Cannot reach WSL ({distro})"))?;
    let text = decode_output(&out.stdout);
    let mut lines = text.lines();
    let home = lines.next().filter(|s| s.starts_with('/')).ok_or_else(|| {
        format!(
            "Cannot read the environment in WSL ({distro}); check that the distribution starts."
        )
    })?;
    let shell = lines
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("/bin/sh")
        .to_owned();
    let login_path = lines
        .filter_map(|line| line.strip_prefix("herdr-path:"))
        .next_back()
        .unwrap_or("/usr/local/bin:/usr/bin:/bin");
    let path = merge_linux_path(home, login_path);
    Ok(Env {
        home: PathBuf::from(home),
        shell,
        path,
    })
}

fn merge_linux_path(home: &str, login_path: &str) -> String {
    let home = home.trim_end_matches('/');
    let usual = [
        format!("{home}/.local/bin"),
        "/usr/local/bin".into(),
        "/home/linuxbrew/.linuxbrew/bin".into(),
        format!("{home}/.local/share/mise/shims"),
        format!("{home}/.nix-profile/bin"),
        "/run/current-system/sw/bin".into(),
        format!("{home}/.cargo/bin"),
        "/usr/bin".into(),
        "/bin".into(),
    ];
    let mut dirs: Vec<String> = login_path
        .split(':')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    for u in usual {
        if !dirs.contains(&u) {
            dirs.push(u);
        }
    }
    dirs.join(":")
}

/// The person's `$HOME` inside the active WSL distribution.
pub fn home() -> Option<PathBuf> {
    environment().ok().map(|e| e.home.clone())
}

/// The person's login `$SHELL` inside the active WSL distribution.
pub fn shell() -> Option<String> {
    environment().ok().map(|e| e.shell.clone())
}

// wsl.exe --cd can print a chdir error and still run the program in `/`.
const EXEC_IN_DIR: &str = r#"
dir=$1
shift
case "$dir" in
    '~') dir=$HOME ;;
    '~/'*) dir=$HOME/${dir#??} ;;
    [A-Za-z]:*|'\\'*|//*) dir=$(command -p wslpath -a -u "$dir") || exit ;;
    /*) ;;
    *) printf 'WSL working directory must be absolute: %s\n' "$dir" >&2; exit 1 ;;
esac
CDPATH= cd -P -- "$dir" || exit
exec "$@"
"#;

// Probing or installing Core must distinguish an unreachable distribution
// from a missing binary. Ordinary launches can still try WSL defaults.
pub(super) fn shell_command() -> Result<Command, String> {
    let env = environment()?;
    Ok(guest_command(OsStr::new("sh"), None, Some(&env)))
}

pub fn command(program: impl AsRef<OsStr>, cwd: Option<&str>) -> Command {
    guest_command(program.as_ref(), cwd, environment().ok().as_deref())
}

fn guest_command(program: &OsStr, cwd: Option<&str>, env: Option<&Env>) -> Command {
    let distro = active().unwrap_or_default();
    let home = env.map_or_else(|| "~".into(), |e| e.home.to_string_lossy());
    let mut c = host_command();
    if !distro.is_empty() {
        c.args(["-d", distro]);
    }
    c.args(["--cd", &home, "-e", "env", "--"]);
    if let Some(e) = env {
        let path = match EXTRA_PATH
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_deref()
        {
            Some(extra) => path_with_core_first(&e.path, extra),
            None => e.path.clone(),
        };
        c.arg(format!("PATH={path}"));
    }
    // WSL does not inherit arbitrary host variables. Preserve the core session
    // explicitly, without replacing the guest's HOME or other Linux settings.
    append_session(&mut c, std::env::var_os("HC_SESSION"));
    if let Some(dir) = cwd.filter(|d| !d.is_empty()) {
        let dir = guest_path(Path::new(dir), distro).unwrap_or_else(|| dir.to_owned());
        c.args(["/bin/sh", "-c", EXEC_IN_DIR, "sh", &dir]);
    }
    c.arg(program);
    c
}

fn append_session(command: &mut Command, session: Option<std::ffi::OsString>) {
    if let Some(session) = session {
        let mut assignment = std::ffi::OsString::from("HC_SESSION=");
        assignment.push(session);
        command.arg(assignment);
    }
}

fn path_with_core_first(path: &str, dir: &str) -> String {
    std::iter::once(dir)
        .chain(path.split(':').filter(|p| *p != dir))
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn guest_exec_requires_the_working_directory() {
        let run = |dir: &Path| {
            Command::new("sh")
                .args(["-c", EXEC_IN_DIR, "sh"])
                .arg(dir)
                .args(["printf", "%s", "literal $HOME; *"])
                .output()
                .unwrap()
        };
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let valid = run(root);
        assert!(valid.status.success());
        assert_eq!(valid.stdout, b"literal $HOME; *");

        let missing = root.join("Cargo.toml/missing");
        let invalid = run(&missing);
        assert!(!invalid.status.success());
        assert!(invalid.stdout.is_empty());
        assert!(String::from_utf8_lossy(&invalid.stderr).contains(&*missing.to_string_lossy()));
    }

    #[test]
    fn session_is_a_literal_environment_assignment() {
        let mut cmd = Command::new("env");
        append_session(&mut cmd, None);
        assert_eq!(cmd.get_args().count(), 0);
        append_session(&mut cmd, Some("session 日本語 $HOME; x".into()));
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            ["HC_SESSION=session 日本語 $HOME; x"]
        );
    }

    #[test]
    fn environment_retries_after_backoff_and_caches_only_success() {
        let mut state = EnvState::Cold;
        assert!(
            state
                .get(Instant::now(), || Err("cold boot".into()))
                .is_err()
        );
        let EnvState::Retry { at, .. } = state else {
            panic!("expected a retry time")
        };
        assert!(
            state
                .get(at + ENV_BACKOFF / 2, || panic!(
                    "backoff must suppress probes"
                ))
                .is_err()
        );
        let value = state
            .get(at + ENV_BACKOFF, || {
                Ok(Env {
                    home: "/home/test".into(),
                    shell: "/bin/bash".into(),
                    path: "/usr/bin".into(),
                })
            })
            .unwrap();
        assert_eq!(value.home, Path::new("/home/test"));
        assert_eq!(
            state
                .get(at + ENV_BACKOFF, || panic!("success must stay cached"))
                .unwrap()
                .shell,
            "/bin/bash"
        );
    }

    #[test]
    fn selected_core_is_first_even_when_already_in_path() {
        assert_eq!(
            path_with_core_first(
                "/usr/local/bin:/opt/chosen/bin:/usr/bin:/opt/chosen/bin",
                "/opt/chosen/bin"
            ),
            "/opt/chosen/bin:/usr/local/bin:/usr/bin"
        );
    }
}
