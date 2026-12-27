//! Desktop commands run locally, inside the active WSL distribution or through Core.
mod programs;
#[cfg(test)]
mod tests;

use crate::workspace::{home, os_home};
pub(crate) use programs::installed;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const EXEC_LIMIT: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub struct Output<T = String> {
    pub code: i32,
    pub stdout: T,
    pub stderr: T,
}

pub fn run(
    command: &str,
    args: &[String],
    cwd: Option<String>,
    on: Option<&str>,
    limit: Duration,
) -> Result<Output, String> {
    let Some(machine) = on else {
        return local(command, args, cwd, limit);
    };
    let result = remote(machine, command, args, cwd, limit)?;
    Ok(Output {
        code: result.code,
        stdout: String::from_utf8_lossy(&result.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&result.stderr).into_owned(),
    })
}

pub fn shell() -> String {
    if let Some(sh) = crate::platform::wsl::shell() {
        return sh;
    }
    if cfg!(windows) {
        let path = std::env::var_os("PATH").unwrap_or_default();
        return std::env::split_paths(&path)
            .map(|dir| dir.join("pwsh.exe"))
            .find(|exe| exe.is_file())
            .map_or_else(
                || "powershell.exe".into(),
                |exe| exe.to_string_lossy().into_owned(),
            );
    }
    std::env::var("SHELL")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/bin/sh".into())
}

fn wsl_host_command(args: &[String], cwd: Option<&str>) -> Result<std::process::Command, String> {
    let cwd = match cwd {
        Some(path) => crate::platform::wsl::host_path_if_active(Path::new(path))?,
        None => os_home(),
    };
    let mut c = crate::platform::wsl::host_command();
    c.args(args).current_dir(cwd);
    Ok(c)
}

fn exec_output(bytes: &[u8], wsl_list: bool) -> String {
    if wsl_list {
        crate::platform::wsl::decode_output(bytes)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn local(
    command: &str,
    args: &[String],
    cwd: Option<String>,
    limit: Duration,
) -> Result<Output, String> {
    let wsl_host = cfg!(windows)
        && (command.eq_ignore_ascii_case("wsl.exe") || command.eq_ignore_ascii_case("wsl"));
    // The core may have no `hc` link beside it (a Windows zip has only herdr-core.exe).
    let program = if command == "hc" {
        crate::core::executable::path()
    } else {
        PathBuf::from(command)
    };
    let mut cmd = if wsl_host {
        wsl_host_command(args, cwd.as_deref())?
    } else if crate::platform::wsl::active().is_some() {
        let mut c = crate::platform::wsl::command(program, cwd.as_deref());
        c.args(args);
        c
    } else {
        let mut c = crate::platform::spawn::detached_command(program);
        c.args(args)
            .current_dir(cwd.map(PathBuf::from).unwrap_or_else(home));
        c
    };
    // Only distro listings use wsl.exe's legacy UTF-16 output. Guest programs
    // return their own bytes, including legitimate UTF-8 NULs and CRLFs.
    let wsl_list = wsl_host && args.first().is_some_and(|a| a == "--list" || a == "-l");
    let output = herdr_shell::capture_host_output(&mut cmd, limit).map_err(|error| {
        if error.kind() == std::io::ErrorKind::TimedOut {
            format!(
                "{command} took longer than {} s and was stopped",
                limit.as_secs_f64()
            )
        } else {
            format!("cannot run {command}: {error}")
        }
    })?;
    Ok(Output {
        code: output.status.code().unwrap_or(-1),
        stdout: exec_output(&output.stdout, wsl_list),
        stderr: exec_output(&output.stderr, wsl_list),
    })
}

pub fn remote(
    machine: &str,
    command: &str,
    args: &[String],
    cwd: Option<String>,
    limit: Duration,
) -> Result<Output<Vec<u8>>, String> {
    let mut hc_args: Vec<String> = vec![
        "exec".into(),
        "--json".into(),
        "--on".into(),
        machine.into(),
        "--timeout".into(),
        limit.as_secs_f64().to_string(),
    ];
    if let Some(c) = cwd {
        hc_args.extend(["--cwd".into(), c]);
    }
    hc_args.push("--".into());
    hc_args.push(command.into());
    hc_args.extend(args.iter().cloned());
    // Let the remote timeout end the program and deliver its result before the wrapper expires.
    let reply = local("hc", &hc_args, None, limit + Duration::from_secs(5))?;
    decode(reply, command, machine, limit)
}

fn decode(
    output: Output,
    command: &str,
    machine: &str,
    limit: Duration,
) -> Result<Output<Vec<u8>>, String> {
    use base64::Engine;
    #[derive(serde::Deserialize)]
    struct Reply {
        error: Option<serde_json::Value>,
        timed_out: Option<bool>,
        code: Option<i32>,
        stdout: Option<String>,
        stderr: Option<String>,
    }
    let reply: Reply = serde_json::from_str(output.stdout.trim())
        .or_else(|_| serde_json::from_str(output.stderr.trim()))
        .map_err(|_| format!("hc exec: {}", output.stderr.trim()))?;
    if let Some(error) = reply.error {
        return Err(error
            .get("message")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("hc exec failed")
            .to_owned());
    }
    if reply.timed_out == Some(true) {
        return Err(format!(
            "{command} took longer than {} s on {machine} and was stopped",
            limit.as_secs_f64()
        ));
    }
    let bytes = |data: Option<String>| {
        base64::engine::general_purpose::STANDARD
            .decode(data.unwrap_or_default())
            .map_err(|e| e.to_string())
    };
    Ok(Output {
        code: reply.code.unwrap_or(-1),
        stdout: bytes(reply.stdout)?,
        stderr: bytes(reply.stderr)?,
    })
}
