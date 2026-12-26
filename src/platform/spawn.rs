//! Starting programs. The app has no console on Windows, so each console
//! program it starts (git, hc, curl) would open a window of its own.

use std::ffi::OsStr;
use std::process::Command;

pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Shells can open /dev/tty even with stdin redirected. Keep captured
/// commands from stopping the app's process group when it is a background job.
pub fn detached_command(program: impl AsRef<OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = command(program);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: setsid is async-signal-safe and runs only in the new child.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    cmd
}

/// Reopen the current app after this process releases its window and Core connection.
pub fn relaunch() -> bool {
    use std::process::Stdio;

    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let mut child;
    #[cfg(windows)]
    {
        let path = exe.to_string_lossy().replace('\'', "''");
        let script = format!(
            "Wait-Process -Id {} -ErrorAction SilentlyContinue; Start-Process '{path}'",
            std::process::id()
        );
        child = command("powershell");
        child.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let bundle = exe.ancestors().nth(3).filter(|path| {
            cfg!(target_os = "macos") && path.extension().is_some_and(|ext| ext == "app")
        });
        let start = if bundle.is_some() {
            r#"open "$1""#
        } else {
            r#"exec "$1""#
        };
        let script = format!(r#"while kill -0 "$0" 2>/dev/null; do sleep 0.1; done; {start}"#);
        child = command("sh");
        child
            .arg("-c")
            .arg(script)
            .arg(std::process::id().to_string())
            .arg(bundle.unwrap_or(&exe))
            .process_group(0);
    }
    child
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}
