use crate::core::remote_shell;
use crate::workspace::programs::powershell_line;

pub(super) enum Program {
    Direct(Vec<String>),
    RemoteAgent(Vec<String>),
}

impl Program {
    pub(super) fn direct(argv: Option<Vec<String>>) -> Self {
        Self::Direct(argv.unwrap_or_default())
    }

    pub(super) fn agent(argv: Option<Vec<String>>, task: Option<&str>, remote: bool) -> Self {
        let Some(mut command) = argv.filter(|args| !args.is_empty()) else {
            return Self::direct(None);
        };
        if let Some(message) = task.map(str::trim).filter(|text| !text.is_empty()) {
            command.push(message.to_owned());
        }
        if remote {
            Self::RemoteAgent(command)
        } else {
            Self::Direct(local_agent(command))
        }
    }

    pub(super) fn run(
        &self,
        mut start: impl FnMut(Vec<String>) -> anyhow::Result<String>,
    ) -> anyhow::Result<String> {
        match self {
            Self::Direct(argv) => start(argv.clone()),
            Self::RemoteAgent(command) => match start(remote_shell::launch(command.clone())) {
                Err(error)
                    if crate::core::error_kind(&error) == Some("spawn_failed")
                        && format!("{error:#}").contains("not found") =>
                {
                    start(vec![
                        "powershell.exe".into(),
                        "-NoLogo".into(),
                        "-NoExit".into(),
                        "-Command".into(),
                        powershell_line(command),
                    ])
                }
                result => result,
            },
        }
    }
}

fn local_agent(cmd: Vec<String>) -> Vec<String> {
    let sh = crate::core::exec::shell();
    if cfg!(windows) && crate::platform::wsl::active().is_none() {
        // PowerShell has no `-ic`: run it, then stay. `&` finds npm's `.cmd` shims too.
        return vec![
            sh,
            "-NoExit".into(),
            "-Command".into(),
            powershell_line(&cmd),
        ];
    }
    // macOS and WSL terminal sessions load login profiles, including their PATH.
    unix_agent_argv(
        sh,
        cmd,
        cfg!(target_os = "macos") || crate::platform::wsl::active().is_some(),
    )
}

fn unix_agent_argv(sh: String, cmd: Vec<String>, login: bool) -> Vec<String> {
    let name = std::path::Path::new(&sh)
        .file_name()
        .and_then(|s| s.to_str());
    if !matches!(name, Some("sh" | "bash" | "zsh" | "dash" | "ksh" | "fish")) {
        // Other shells cannot parse our wrapper: sh uses the same runtime PATH as the
        // installed check (`programs::installed_here`), then the person's shell takes over.
        // Under WSL, keep the inherited guest PATH instead of exporting the Windows PATH.
        let path = if crate::platform::wsl::active().is_some() {
            String::new()
        } else {
            std::env::var("PATH")
                .map(|p| format!("PATH='{}' ", p.replace('\'', "'\\''")))
                .unwrap_or_default()
        };
        let mut run = vec![
            "/bin/sh".into(),
            "-c".into(),
            format!("{path}\"$@\"; exec \"$0\" -i"),
            sh,
        ];
        run.extend(cmd);
        return run;
    }
    let fish = name == Some("fish");
    let script = match (fish, login) {
        (true, true) => "command $argv[2..]; exec $argv[1] -li",
        (true, false) => "command $argv[2..]; exec $argv[1] -i",
        (false, true) => "\"$@\"; exec \"$0\" -li",
        (false, false) => "\"$@\"; exec \"$0\" -i",
    };
    let mut run = vec![
        sh.clone(),
        if login { "-lic" } else { "-ic" }.into(),
        script.into(),
        sh,
    ];
    run.extend(cmd);
    run
}

#[cfg(test)]
mod tests {
    use super::Program;

    fn missing_shell(message: &str) -> anyhow::Error {
        anyhow::Error::new(crate::core::RpcError(
            serde_json::json!({"message": message, "data": {"kind": "spawn_failed"}}),
        ))
    }

    #[test]
    fn only_a_remote_agent_can_retry_in_powershell() {
        let args = ["sh", "-c", "literal", "sh", "tool"].map(String::from);
        let mut calls = Vec::new();
        let result = Program::direct(Some(args.to_vec())).run(|argv| {
            calls.push(argv);
            Err(missing_shell("sh not found"))
        });
        assert!(result.is_err());
        assert_eq!(calls, [args]);

        let remote = Program::agent(
            Some(vec!["agent".into()]),
            Some("  a 'quoted' task  "),
            true,
        );
        let mut calls = Vec::new();
        let terminal = remote
            .run(|argv| {
                calls.push(argv);
                if calls.len() == 1 {
                    Err(missing_shell("sh not found"))
                } else {
                    Ok("t1".into())
                }
            })
            .unwrap();
        assert_eq!(terminal, "t1");
        assert_eq!(calls.len(), 2);
        assert!(calls[0].ends_with(&["agent".into(), "a 'quoted' task".into()]));
        assert_eq!(
            calls[1],
            [
                "powershell.exe",
                "-NoLogo",
                "-NoExit",
                "-Command",
                "& 'agent' 'a ''quoted'' task'"
            ]
        );
    }

    #[test]
    fn remote_agents_do_not_retry_an_ambiguous_start() {
        let remote = Program::agent(Some(vec!["agent".into()]), None, true);
        let mut calls = 0;
        let result = remote.run(|_| {
            calls += 1;
            Err(missing_shell("the holder did not answer"))
        });
        assert!(result.is_err());
        assert_eq!(calls, 1);
    }

    #[test]
    fn agent_commands_keep_arguments_out_of_shell_source() {
        let cmd = vec![
            "agent".to_owned(),
            "a 'quoted' task; $(not-a-command)\nnext line".to_owned(),
            "".to_owned(),
        ];
        for login in [false, true] {
            for sh in ["/bin/bash", "/bin/zsh", "/bin/sh", "/bin/dash", "/bin/fish"] {
                let run = super::unix_agent_argv(sh.into(), cmd.clone(), login);
                assert_eq!(run[0], sh);
                assert_eq!(run[1], if login { "-lic" } else { "-ic" });
                assert_eq!(run[3], sh);
                assert_eq!(run[4..], cmd);
                let expected = match (sh.ends_with("/fish"), login) {
                    (true, true) => "command $argv[2..]; exec $argv[1] -li",
                    (true, false) => "command $argv[2..]; exec $argv[1] -i",
                    (false, true) => "\"$@\"; exec \"$0\" -li",
                    (false, false) => "\"$@\"; exec \"$0\" -i",
                };
                assert_eq!(run[2], expected);
                // Whatever the wrapper, a pane shows the agent it runs, not the shell.
                let agent = super::unix_agent_argv(sh.into(), vec!["cursor-agent".into()], login);
                assert_eq!(
                    crate::workspace::programs::of(None, &agent)["key"],
                    "cursor",
                    "{agent:?}"
                );
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn other_shells_run_the_command_on_the_app_path_then_return_to_the_shell() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = crate::test_home();
        let dir = scratch.path();
        // Stands in for nushell: it would fail on sh syntax, so it only records how it was started.
        let nu = dir.join("nu");
        std::fs::write(&nu, "#!/bin/sh\nprintf 'shell:%s\\n' \"$@\"\n").unwrap();
        std::fs::set_permissions(&nu, std::fs::Permissions::from_mode(0o755)).unwrap();
        let task = "a 'quoted' task; $(not-a-command)\nnext line";
        // `env` is found only on this PATH, not on the PATH the terminal starts with.
        let cmd = vec![
            "env".to_owned(),
            "printf".to_owned(),
            "[%s]\n".to_owned(),
            task.to_owned(),
            "".to_owned(),
        ];
        for login in [false, true] {
            let run = super::unix_agent_argv(nu.to_string_lossy().into(), cmd.clone(), login);
            let out = std::process::Command::new(&run[0])
                .args(&run[1..])
                .env("PATH", "/nonexistent")
                .output()
                .unwrap();
            assert_eq!(
                String::from_utf8(out.stdout).unwrap(),
                format!("[{task}]\n[]\nshell:-i\n")
            );
        }
    }
}
