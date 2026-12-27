use super::{
    environment::shell_command,
    process::{WSL_TIMEOUT, decode_output, require_success, run},
};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::OnceLock;
use std::time::Duration;

const INSTALL_TIMEOUT: Duration = Duration::from_secs(5 * 60);
fn find_core_script() -> &'static str {
    static SCRIPT: OnceLock<String> = OnceLock::new();
    SCRIPT.get_or_init(|| include_str!("find-core.sh").replace("\r\n", "\n"))
}

/// Finds `herdr-core` (`hc`) inside the active WSL distribution.
pub fn find_core(configured: Option<&str>) -> Result<Option<PathBuf>, String> {
    probe_core(OsStr::new(configured.unwrap_or("")), "find").map(|bin| bin.map(PathBuf::from))
}

fn probe_core(candidate: &OsStr, mode: &str) -> Result<Option<String>, String> {
    let mut cmd = shell_command()?;
    cmd.args(["-c", find_core_script(), "sh"])
        .arg(candidate)
        .arg(mode);
    let out = run(cmd, WSL_TIMEOUT)?;
    core_probe_result(&out)
}

fn core_probe_result(out: &Output) -> Result<Option<String>, String> {
    if out.status.code() == Some(3) {
        return Ok(None);
    }
    require_success(out, "Cannot reach the selected WSL distribution")?;
    let text = decode_output(&out.stdout);
    let found = text
        .lines()
        .next()
        .filter(|s| !s.is_empty())
        .ok_or("WSL returned an empty herdr-core probe; check the selected distribution.")?;
    Ok(Some(found.to_owned()))
}

/// Checks a guest binary without allowing an unbounded WSL version probe.
pub fn version(bin: &Path) -> Result<Option<String>, String> {
    probe_core(bin.as_os_str(), "version")
}

/// Installs the Linux `herdr-core` release inside the active WSL distribution.
pub fn install_core(releases: &str) -> Result<PathBuf, String> {
    let mut cmd = shell_command()?;
    cmd.args([
        "-c",
        "script=$(curl -fsSL -- \"$1/core/install.sh\") && printf '%s\\n' \"$script\" | sh",
        "sh",
        releases,
    ]);
    let out = run(cmd, INSTALL_TIMEOUT)?;
    if !out.status.success() {
        let err = decode_output(&out.stderr).trim().to_owned();
        return Err(if err.is_empty() {
            "the installer failed in WSL".into()
        } else {
            err
        });
    }
    probe_core(OsStr::new(""), "installed")?
        .map(PathBuf::from)
        .ok_or_else(|| "installed in WSL, but herdr-core doesn't run".into())
}

#[cfg(all(test, unix))]
mod tests;
