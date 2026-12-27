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
                "core::exec::tests::hc_runs_the_core_the_app_uses_even_without_an_hc_link",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let scratch = crate::test_home();
    let dir = scratch.path();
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
    crate::core::executable::use_core(core);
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
                    "$HERDR_TEST_BINARY" --exact core::exec::tests::exec_keeps_a_background_job_running &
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
