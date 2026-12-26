//! Desktop commands run locally, inside the active WSL distribution or through Core.
use crate::workspace::{home, os_home};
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
    if let Some(sh) = crate::wsl::shell() {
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
        Some(path) => crate::wsl::host_path_if_active(Path::new(path))?,
        None => os_home(),
    };
    let mut c = crate::wsl::host_command();
    c.args(args).current_dir(cwd);
    Ok(c)
}

fn exec_output(bytes: &[u8], wsl_list: bool) -> String {
    if wsl_list {
        crate::wsl::decode_output(bytes)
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
        crate::core_bin::path()
    } else {
        PathBuf::from(command)
    };
    let mut cmd = if wsl_host {
        wsl_host_command(args, cwd.as_deref())?
    } else if crate::wsl::active().is_some() {
        let mut c = crate::wsl::command(program, cwd.as_deref());
        c.args(args);
        c
    } else {
        let mut c = crate::spawn::detached_command(program);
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

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "linux")]
    use std::process::Stdio;

    #[test]
    fn remote_output_retains_bytes_and_rejects_invalid_exit_codes() {
        let result = |s: &str| {
            decode(
                Output {
                    code: 0,
                    stdout: s.into(),
                    stderr: String::new(),
                },
                "cat",
                "dev",
                EXEC_LIMIT,
            )
        };
        let output = result(r#"{"code":17,"stdout":"AP8=","stderr":"Cg=="}"#).unwrap();
        assert_eq!(output.code, 17);
        assert_eq!(output.stdout, [0, 255]);
        assert_eq!(output.stderr, [10]);
        assert!(result(r#"{"code":4294967296}"#).is_err());
        assert!(result(r#"{"code":0,"stderr":"?"}"#).is_err());
        assert!(
            result(r#"{"timed_out":true}"#)
                .unwrap_err()
                .contains("on dev")
        );
        let error = decode(
            Output {
                code: 1,
                stdout: String::new(),
                stderr: r#"{"error":{"message":"offline"}}"#.into(),
            },
            "cat",
            "dev",
            EXEC_LIMIT,
        );
        assert_eq!(error.unwrap_err(), "offline");
    }
    #[test]
    fn wsl_host_exec_preserves_explicit_cwd_and_guest_output_bytes() {
        let cwd = Path::new(r"C:\Users\Alice Smith\repo");
        let command =
            wsl_host_command(&["-e".into(), "pwd".into()], Some(cwd.to_str().unwrap())).unwrap();
        assert_eq!(command.get_current_dir(), Some(cwd));
        assert_eq!(exec_output(b"a\0b\r\n", false), "a\0b\r\n");
        let list: Vec<u8> = "Ubuntu\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(exec_output(&list, true), "Ubuntu\n");
    }

    #[test]
    fn hc_runs_the_core_the_app_uses_even_without_an_hc_link() {
        const CHILD: &str = "HERDR_TEST_HC_IS_THE_CORE";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "exec::tests::hc_runs_the_core_the_app_uses_even_without_an_hc_link",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let dir = std::env::temp_dir().join(format!("herdr-hc-is-the-core-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(unix)]
        let core = {
            use std::os::unix::fs::PermissionsExt;
            let core = dir.join("herdr-core");
            std::fs::write(&core, "#!/bin/sh\necho \"the chosen core: $*\"\n").unwrap();
            std::fs::set_permissions(&core, std::fs::Permissions::from_mode(0o755)).unwrap();
            core
        };
        #[cfg(windows)]
        let core = {
            let core = dir.join("herdr-core.cmd");
            std::fs::write(&core, "@echo the chosen core: %*\r\n").unwrap();
            core
        };
        crate::core_bin::use_core(core);
        let Output {
            code,
            stdout,
            stderr,
        } = local("hc", &["ls".into()], None, Duration::from_secs(5)).unwrap();
        assert_eq!(
            (code, stdout.trim()),
            (0, "the chosen core: ls"),
            "{stderr}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn exec_deadline_includes_pipes_still_open_after_exit() {
        let args = ["-c".into(), "sleep 0.6 & printf parent".into()];
        let error = local("sh", &args, None, Duration::from_millis(150)).unwrap_err();
        assert!(error.contains("0.15 s"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn desktop_exec_drains_after_the_output_limit_and_keeps_stderr() {
        let args = [
            "-c".into(),
            "head -c 8500000 /dev/zero; printf done >&2".into(),
        ];
        let Output {
            code,
            stdout: out,
            stderr: err,
        } = local("sh", &args, None, Duration::from_secs(10)).unwrap();
        assert_eq!((code, out.len(), err.as_str()), (0, 8 << 20, "done"));
    }

    #[cfg(unix)]
    #[test]
    fn exec_uses_the_requested_deadline_and_reports_it() {
        let args = ["-c".into(), "sleep 0.15; printf done".into()];
        let error = local("sh", &args, None, Duration::from_millis(30)).unwrap_err();
        assert!(error.contains("0.03 s"), "{error}");
        let Output { code, stdout, .. } = local("sh", &args, None, Duration::from_secs(2)).unwrap();
        assert_eq!((code, stdout.as_str()), (0, "done"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn exec_keeps_a_background_job_running() {
        const CHILD: &str = "HERDR_TEST_BACKGROUND_EXEC";
        if std::env::var_os(CHILD).is_some() {
            let args = ["--noprofile", "--norc", "-ic", "printf ready"].map(String::from);
            let Output {
                code,
                stdout,
                stderr,
            } = local("/bin/bash", &args, None, Duration::from_secs(2)).unwrap();
            assert_eq!((code, stdout.as_str()), (0, "ready"), "{stderr}");
            return;
        }

        // util-linux `script` gives Bash a real controlling PTY; some desktops don't have it.
        if std::process::Command::new("script")
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("skipped: util-linux script is not installed");
            return;
        }
        // Give Bash a real controlling PTY and run the test in a background job.
        let output = std::process::Command::new("timeout")
            .args([
                "15s",
                "script",
                "-qec",
                r#"exec /bin/bash --noprofile --norc -mc '
                    "$HERDR_TEST_BINARY" --exact exec::tests::exec_keeps_a_background_job_running &
                    child=$!
                    wait "$child"
                    status=$?
                    if [ "$status" -ne 0 ]; then
                        jobs -l
                        kill -KILL -- "-$child" 2>/dev/null || :
                    fi
                    exit "$status"
                '"#,
                "/dev/null",
            ])
            .env(CHILD, "1")
            .env("HERDR_TEST_BINARY", std::env::current_exe().unwrap())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "background job: {}\n{}{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
