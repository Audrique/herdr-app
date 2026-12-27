//! Execute against the originating connection. A failed check never starts a process.
use super::{Destination, TerminalLaunch, project, reopen};
use crate::{core::Core, window::home};
use serde_json::{Value, json};
use std::sync::Arc;

pub(super) enum Checks {
    Ordinary,
    Project,
    Reopen { check: reopen::Check, saved: bool },
}

impl Checks {
    pub(super) fn saved_session(&self) -> bool {
        matches!(self, Self::Project | Self::Reopen { saved: true, .. })
    }
}

pub(super) struct StartedTerminal {
    origin: Arc<Core>,
    pub(super) address: String,
    pub(super) cwd: String,
}

impl StartedTerminal {
    // Cleanup must never address a replacement Core, even after the window disappears.
    pub(super) fn discard(&self, executor: &gpui::BackgroundExecutor) {
        let core = self.origin.clone();
        let address = self.address.clone();
        executor
            .spawn(async move {
                if let Err(error) = core.kill(&address) {
                    tracing::warn!(
                        "cannot retire {address} after losing its window or connection: {error:#}"
                    );
                }
            })
            .detach();
    }
}

impl TerminalLaunch {
    pub(super) fn run(
        self,
        core: Arc<Core>,
        display: Value,
        checks: Checks,
    ) -> (Destination, Result<StartedTerminal, String>) {
        let started = self.start(core, display, checks);
        (self.destination, started)
    }

    fn start(
        &self,
        core: Arc<Core>,
        display: Value,
        checks: Checks,
    ) -> Result<StartedTerminal, String> {
        let target = &self.destination;
        if target.machine.is_some() && !matches!(checks, Checks::Ordinary) {
            return Err("saved sessions are local".into());
        }
        if let Checks::Reopen { check, .. } = &checks {
            check.verify(&core)?;
        }
        let on = target.machine.as_deref();
        let labels = json!({
            "herdr.space": crate::model::local_id(&target.space, on),
            "herdr.tab": crate::model::local_id(&target.tab, on),
            "herdr.seen": "0",
            "herdr.launch": target.pane,
        });
        let (address, cwd) = run_following_folder(self.cwd.clone(), self.follow, on, |cwd| {
            self.program.run(|argv| {
                core.run(
                    argv,
                    cwd.clone(),
                    labels.clone(),
                    on,
                    target.size,
                    display.clone(),
                )
            })
        })
        .map_err(|e| {
            // Core's spawn error can name the shell even when only the cwd is missing.
            if checks.saved_session()
                && on.is_none()
                && crate::platform::wsl::active().is_none()
                && let Some(message) = project::folder_error(&self.cwd)
            {
                return message;
            }
            format!("cannot start a terminal: {e:#}")
        })?;
        Ok(StartedTerminal {
            origin: core,
            address,
            cwd,
        })
    }
}

/// A failed implicit folder gets one retry in the machine's home, without local probes.
fn run_following_folder(
    mut folder: String,
    follow: bool,
    on: Option<&str>,
    mut run: impl FnMut(Option<String>) -> anyhow::Result<String>,
) -> anyhow::Result<(String, String)> {
    let result = run(Some(folder.clone()).filter(|f| !f.is_empty()));
    let address = match result {
        // A missing folder and a missing program both report spawn_failed. The holder's
        // timeout may still create a terminal, so never retry that ambiguous outcome.
        Err(e)
            if follow
                && !folder.is_empty()
                && crate::core::error_kind(&e) == Some("spawn_failed")
                && !format!("{e:#}").contains("the holder did not answer") =>
        {
            folder = if on.is_some() { String::new() } else { home() };
            run(Some(folder.clone()).filter(|f| !f.is_empty()))?
        }
        result => result?,
    };
    Ok((address, folder))
}

#[cfg(test)]
mod tests {
    #[test]
    fn terminal_folders_retry_only_definite_spawn_failures_in_home() {
        let failed = |message| {
            anyhow::Error::new(crate::core::RpcError(
                serde_json::json!({"message": message, "data": {"kind": "spawn_failed"}}),
            ))
        };
        let mut folders = Vec::new();
        let result = super::run_following_folder("deleted".into(), true, None, |folder| {
            folders.push(folder.clone());
            if folder.as_deref() == Some("deleted") {
                Err(failed("invalid directory"))
            } else {
                Ok("t2".into())
            }
        })
        .unwrap();
        assert_eq!(folders, vec![Some("deleted".into()), Some(super::home())]);
        assert_eq!(result, ("t2".into(), super::home()));
        let result =
            super::run_following_folder("/remote/deleted".into(), true, Some("remote"), |folder| {
                if folder.is_some() {
                    Err(failed("invalid directory"))
                } else {
                    Ok("remote/t2".into())
                }
            })
            .unwrap();
        assert_eq!(result, ("remote/t2".into(), String::new()));
        for (follow, folder, message) in [
            (false, "explicit", "invalid directory"),
            (true, "", "invalid directory"),
            (true, "inherited", "the holder did not answer"),
        ] {
            let mut calls = 0;
            assert!(
                super::run_following_folder(folder.into(), follow, None, |_| {
                    calls += 1;
                    Err(failed(message))
                })
                .is_err()
            );
            assert_eq!(calls, 1);
        }
        let mut calls = 0;
        assert!(
            super::run_following_folder("inherited".into(), true, None, |_| {
                calls += 1;
                Err(anyhow::anyhow!("lost the core"))
            })
            .is_err()
        );
        assert_eq!(calls, 1);
        let mut calls = 0;
        let result = super::run_following_folder("existing".into(), true, None, |_| {
            calls += 1;
            Ok("t1".into())
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(result, ("t1".into(), "existing".into()));
        let mut calls = 0;
        let error = super::run_following_folder("deleted".into(), true, None, |_| {
            calls += 1;
            Err(failed(if calls == 1 { "first" } else { "second" }))
        })
        .unwrap_err();
        assert_eq!(calls, 2);
        assert!(error.to_string().contains("second"));
    }
}
