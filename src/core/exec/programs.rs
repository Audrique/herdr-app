//! Look up startable programs using the same shell and machine as the launch.
use super::{EXEC_LIMIT, Output, run, shell};
use crate::workspace::programs::{executable_name, powershell_quote};

pub fn installed(commands: &[String], on: Option<&str>) -> Result<Vec<String>, String> {
    if commands.is_empty() {
        return Ok(Vec::new());
    }
    // Each found one as a marked line: an interactive shell may print its own
    // things (a prompt's escapes, a greeting) around the answer.
    let result = match on {
        Some(_) => {
            let argv = crate::core::remote_shell::check(commands);
            match run(&argv[0], &argv[1..], None, on, EXEC_LIMIT) {
                Err(e) if e.contains("cannot start sh: program not found") => run(
                    "powershell.exe",
                    &installed_powershell(commands),
                    None,
                    on,
                    EXEC_LIMIT,
                ),
                result => result,
            }
        }
        None if cfg!(windows) && crate::platform::wsl::active().is_none() => {
            // The core refreshes user/system PATH; the app may have inherited only the system PATH.
            let mut args = vec!["exec".into(), "--".into(), shell()];
            args.extend(installed_powershell(commands));
            run(
                &crate::core::executable::path().to_string_lossy(),
                &args,
                None,
                None,
                EXEC_LIMIT,
            )
        }
        None => return installed_here(&shell(), commands),
    };
    installed_result(commands, result)
}

fn installed_here(shell: &str, commands: &[String]) -> Result<Vec<String>, String> {
    let mode = if cfg!(target_os = "macos") || crate::platform::wsl::active().is_some() {
        "-lic"
    } else {
        "-ic"
    };
    let line = installed_line(commands, executable_name(shell) == "fish");
    installed_result(
        commands,
        run(shell, &[mode.into(), line], None, None, EXEC_LIMIT),
    )
    .or_else(|err| {
        // A shell that can't run the check (nushell): sh searches the runtime PATH,
        // which is where agents for such shells start.
        let sh = run(
            "/bin/sh",
            &["-c".into(), installed_line(commands, false)],
            None,
            None,
            EXEC_LIMIT,
        );
        installed_result(commands, sh).map_err(|_| err)
    })
}

fn installed_result(
    commands: &[String],
    result: Result<Output, String>,
) -> Result<Vec<String>, String> {
    let Output {
        code,
        stdout: out,
        stderr: err,
    } = result?;
    if code != 0 || !out.lines().any(|line| line == "herdr-check-complete") {
        return Err(format!(
            "could not check installed agents (exit {code}): {}",
            err.trim()
        ));
    }
    let found: std::collections::HashSet<&str> = out
        .split("herdr-has:")
        .skip(1)
        .filter_map(|s| s.split_whitespace().next())
        .collect();
    Ok(commands
        .iter()
        .filter(|c| found.contains(c.as_str()))
        .cloned()
        .collect())
}

fn installed_powershell(commands: &[String]) -> Vec<String> {
    let list = commands
        .iter()
        .map(|c| powershell_quote(c))
        .collect::<Vec<_>>()
        .join(",");
    let script = format!(
        "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); foreach($c in @({list})){{ if(Get-Command $c -ErrorAction SilentlyContinue){{ \"herdr-has:$c\" }} }}; \"herdr-check-complete\""
    );
    vec!["-NoLogo".into(), "-Command".into(), script]
}

/// Check in the shell itself for functions, but not aliases (`"$@"` cannot run them).
fn installed_line(commands: &[String], fish: bool) -> String {
    let checks = commands
        .iter()
        .map(|c| {
            let word = format!("'{}'", c.replace('\'', "'\\''"));
            let unalias = if fish {
                String::new()
            } else {
                format!("unalias -- {word} 2>/dev/null; ")
            };
            format!(
                "{unalias}command -v {word} >/dev/null 2>&1 && printf 'herdr-has:%s\\n' {word};"
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    format!("{checks} printf '\\nherdr-check-complete\\n'")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn powershell_checks_keep_command_names_literal() {
        let argv = installed_powershell(&[
            "claude".into(),
            "missing'command; $x".into(),
            "O’Brien".into(),
        ]);
        assert_eq!(argv[..2], ["-NoLogo", "-Command"]);
        assert!(argv[2].contains("@('claude','missing''command; $x','O’’Brien')"));
        assert!(argv[2].contains("[Console]::OutputEncoding"));
    }

    #[cfg(windows)]
    #[test]
    fn powershell_finds_installed_commands() {
        let commands = ["cmd.exe".into(), "herdr_missing_agent_440".into()];
        let result = run(
            "powershell.exe",
            &installed_powershell(&commands),
            None,
            None,
            EXEC_LIMIT,
        );
        assert_eq!(installed_result(&commands, result).unwrap(), ["cmd.exe"]);
    }

    #[cfg(unix)]
    #[test]
    fn installed_checks_functions_and_quoted_names_but_not_aliases() {
        let commands = [
            "issue57_function",
            "issue57_alias",
            "printf",
            "missing'command; false",
        ]
        .map(String::from);
        let line = installed_line(&commands, false);
        let out = std::process::Command::new("sh")
            .args([
                "-c",
                &format!("issue57_function() {{ :; }}; alias issue57_alias='printf alias'; {line}"),
            ])
            .output()
            .unwrap();
        assert!(out.status.success());
        assert_eq!(
            installed_result(
                &commands,
                Ok(Output {
                    code: 0,
                    stdout: String::from_utf8(out.stdout).unwrap(),
                    stderr: String::new()
                })
            )
            .unwrap(),
            ["issue57_function", "printf"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_check_runs_in_the_persons_shell_and_falls_back_to_sh_only_when_it_cannot() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = crate::test_home();
        let dir = scratch.path();
        std::fs::create_dir_all(dir.join("rc")).unwrap();
        let script = |name: &str, body: &str| {
            let path = dir.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path.to_string_lossy().into_owned()
        };
        // Only the person's shell can find it: its rc adds `rc` to PATH.
        script("rc/issue240-rc-agent", "");
        // A sh-compatible shell under a name nothing knows; and nushell, which rejects sh syntax.
        let posix = script(
            "mksh-custom",
            &format!(
                "PATH={}:$PATH exec /bin/sh \"$@\"",
                dir.join("rc").display()
            ),
        );
        let nu = script("nu", "echo \"Error: nu::parser::shell_outerr\" >&2\nexit 1");
        let commands = ["sh", "issue240-rc-agent", "issue240-missing-agent"].map(String::from);
        let (posix, nu) = (
            installed_here(&posix, &commands),
            installed_here(&nu, &commands),
        );
        assert_eq!(posix.unwrap(), ["sh", "issue240-rc-agent"]);
        assert_eq!(nu.unwrap(), ["sh"]);
    }

    #[test]
    fn installed_check_failures_are_not_missing_agents() {
        let commands = ["claude".into()];
        assert_eq!(
            installed_result(
                &commands,
                Ok(Output {
                    code: 0,
                    stdout: "\nherdr-check-complete\n".into(),
                    stderr: String::new()
                })
            )
            .unwrap(),
            Vec::<String>::new()
        );
        assert!(
            installed_result(&commands, Err("machine offline".into()))
                .unwrap_err()
                .contains("machine offline")
        );
        for (code, output) in [
            (1, "herdr-check-complete\n"),
            (0, ""),
            (0, "herdr-has:claude\n"),
        ] {
            assert!(
                installed_result(
                    &commands,
                    Ok(Output {
                        code,
                        stdout: output.into(),
                        stderr: "shell failed".into()
                    })
                )
                .is_err()
            );
        }
    }
}
