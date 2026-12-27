//! Running "This computer" inside a WSL distribution on Windows.
//!
//! When `wsl` is set in `settings.json` on Windows, `herdr-core` (`hc`), local
//! terminals, and local mod commands run inside that distribution via `wsl.exe`
//! while `herdr-app` itself and `~/.config/herdr-app` stay on the Windows host.

mod core;
mod environment;
mod paths;
mod process;
mod text;

pub use core::{find_core, install_core, version};
pub use environment::{command, home, prepend_path, shell};
pub(crate) use paths::guest_path;
pub use paths::{file_link_paths, host_path_if_active, linux_path_if_active};
pub use process::decode_output;
pub use text::write_text;

use std::process::{Command, Stdio};
use std::sync::OnceLock;

static DISTRO: OnceLock<Option<String>> = OnceLock::new();
/// Sets the WSL distribution this process uses for "This computer" (Windows only).
pub fn init(distro: Option<String>) {
    let active = if cfg!(windows) {
        distro
            .map(|d| d.trim().to_owned())
            .filter(|d| !d.is_empty())
    } else {
        let _ = distro;
        None
    };
    let _ = DISTRO.set(active);
}

/// The active WSL distribution name, when running on Windows with `wsl` configured.
pub fn active() -> Option<&'static str> {
    DISTRO.get().and_then(Option::as_deref)
}

/// A `wsl.exe` command on the Windows host with UTF-8 output enabled.
pub fn host_command() -> Command {
    let mut c = crate::platform::spawn::command("wsl.exe");
    c.env("WSL_UTF8", "1");
    c
}

pub fn keep_awake(start: bool) {
    use base64::Engine as _;

    let Some(distro) = active() else { return };
    // Match the full marked argument list in this Windows login session.
    // The launcher exits immediately, leaving only the WSL client.
    let script = r#"
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$lock = [Threading.Mutex]::new($false, 'Local\HerdrAppWslKeepAwake')
if (!$lock.WaitOne(5000)) { return }
try {
    $distro = $env:HERDR_WSL_DISTRO
    if ($distro -match '[\s"]') {
        $distro = '"' + ($distro -replace '(\\*)"', '$1$1\"' -replace '(\\+)$', '$1$1') + '"'
    }
    $arguments = '-d ' + $distro + ' --exec sh -c "exec tail -f /dev/null" herdr-app-keep-awake'
    $session = (Get-Process -Id $PID).SessionId
    $keepers = Get-CimInstance Win32_Process -Filter "Name = 'wsl.exe' AND SessionId = $session" |
        Where-Object { $_.CommandLine -and $_.CommandLine.TrimEnd().EndsWith(" $arguments", [StringComparison]::OrdinalIgnoreCase) }
    if ($env:HERDR_WSL_AWAKE -eq '1') {
        if (!$keepers) {
            Start-Process "$env:SystemRoot\System32\wsl.exe" -ArgumentList $arguments -WindowStyle Hidden
        }
    } else {
        $keepers | ForEach-Object { Stop-Process -Id $_.ProcessId -ErrorAction SilentlyContinue }
    }
} finally {
    $lock.ReleaseMutex()
    $lock.Dispose()
}
"#;
    let script = base64::engine::general_purpose::STANDARD.encode(
        script
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    );
    if let Err(error) = crate::platform::spawn::command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &script])
        .env("HERDR_WSL_DISTRO", distro)
        .env("HERDR_WSL_AWAKE", if start { "1" } else { "0" })
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
    {
        tracing::warn!("cannot manage the WSL keep-awake client: {error}");
    }
}
