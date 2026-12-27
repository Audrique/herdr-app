use super::*;
use std::process::Command;

#[test]
fn core_probe_distinguishes_missing_from_unreachable() {
    use std::os::unix::process::ExitStatusExt;
    let output = |code, stdout: &[u8]| Output {
        status: std::process::ExitStatus::from_raw(code << 8),
        stdout: stdout.to_vec(),
        stderr: b"distribution unavailable".to_vec(),
    };
    assert_eq!(core_probe_result(&output(3, b"")), Ok(None));
    assert!(
        core_probe_result(&output(1, b""))
            .unwrap_err()
            .contains("distribution unavailable")
    );
    assert_eq!(
        core_probe_result(&output(0, b"/home/test/hc\n")),
        Ok(Some("/home/test/hc".into()))
    );
    assert!(core_probe_result(&output(0, b"")).is_err());
}

#[test]
fn core_probe_preserves_spaces_quotes_and_globs() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = crate::test_home();
    let root = scratch.path();
    let home = root.join("home O'Brien [literal]");
    let bin = home.join(".local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let core = bin.join("hc");
    std::fs::write(&core, "#!/bin/sh\nprintf 'hc 0.1.0\\n'\n").unwrap();
    std::fs::set_permissions(&core, std::fs::Permissions::from_mode(0o755)).unwrap();
    let probe = |configured: &str, shell: &Path| {
        Command::new("/bin/sh")
            .args(["-c", find_core_script(), "sh", configured])
            .env("HOME", &home)
            .env("SHELL", shell)
            .env("PATH", "/nonexistent")
            .env("PROBE_CORE", &core)
            .output()
            .unwrap()
    };
    for configured in [core.to_str().unwrap(), "~/.local/bin/hc", ""] {
        let out = probe(configured, Path::new("/bin/false"));
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8(out.stdout)
                .unwrap()
                .trim_end_matches('\n'),
            core.to_str().unwrap()
        );
    }
    // A login shell may itself live at a path containing spaces.
    let login = root.join("login shell");
    std::fs::write(&login, "#!/bin/sh\nprintf '%s\\n' \"$PROBE_CORE\"\n").unwrap();
    std::fs::set_permissions(&login, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = probe("", &login);
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout)
            .unwrap()
            .trim_end_matches('\n'),
        core.to_str().unwrap()
    );
    // A configured executable that isn't hc must not prevent usual-dir discovery.
    let fake = root.join("not hc");
    std::fs::write(&fake, "#!/bin/sh\necho other\n").unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        probe(fake.to_str().unwrap(), Path::new("/bin/false"))
            .status
            .success()
    );
    // A Windows core left in settings must be skipped, without even running it.
    let windows = root.join("hc.ExE");
    let marker = root.join("host-was-run");
    std::fs::write(
        &windows,
        format!(
            "#!/bin/sh\nprintf ran > '{}'\necho 'hc 0.1.0'\n",
            marker.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&windows, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = probe(windows.to_str().unwrap(), Path::new("/bin/false"));
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout)
            .unwrap()
            .trim_end_matches('\n'),
        core.to_str().unwrap()
    );
    assert!(!marker.exists());
    // An extensionless symlink must not execute PE bytes, in either probe mode.
    std::fs::write(
        &windows,
        format!(
            "MZ=1\nprintf ran > '{}'\necho 'hc 0.1.0'\n",
            marker.display()
        ),
    )
    .unwrap();
    let alias = root.join("renamed hc");
    std::os::unix::fs::symlink(&windows, &alias).unwrap();
    let out = probe(alias.to_str().unwrap(), Path::new("/bin/false"));
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim_end(),
        core.to_str().unwrap()
    );
    let version = |bin: &Path| {
        Command::new("/bin/sh")
            .args(["-c", find_core_script(), "sh"])
            .arg(bin)
            .arg("version")
            .output()
            .unwrap()
    };
    assert_eq!(version(&alias).status.code(), Some(3));
    assert!(!marker.exists());
    assert!(
        version(&core).status.success(),
        "guest scripts are valid cores"
    );
    // Install must return the freshly installed binary, not the first hc on PATH.
    let installed = root.join("herdr-core");
    std::os::unix::fs::symlink(&core, &installed).unwrap();
    let out = Command::new("/bin/sh")
        .args(["-c", find_core_script(), "sh", "", "installed"])
        .env("HC_INSTALL_DIR", root)
        .env("PATH", &bin)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim_end(),
        installed.to_str().unwrap()
    );
}
