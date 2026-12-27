use super::{opt_str, previews, strings, worker};
use crate::{core::exec::EXEC_LIMIT, mods::to_host};
use herdr_shell::{HostError, HostModule, HostObject, HostValue};
use serde_json::{Value, json};
use std::time::Duration;

const EXEC_MAX: Duration = Duration::from_secs(600);

fn exec_limit(options: Option<&HostValue>) -> Result<Duration, HostError> {
    match options.and_then(|o| o.get("timeout")) {
        // `timeout: undefined` reaches here as Null: both mean the default, as omitting it does.
        None | Some(HostValue::Null) => Ok(EXEC_LIMIT),
        Some(HostValue::Number(ms)) if ms.is_finite() && *ms > 0.0 => Ok(Duration::from_secs_f64(
            ms.min(EXEC_MAX.as_millis() as f64) / 1000.0,
        )),
        _ => Err(HostError::new(
            "timeout must be a positive number of milliseconds",
        )),
    }
}

/// The agents a machine can start (`knownAgents()`), asked at most once a minute.
fn known_agents(on: Option<String>, list: Vec<Value>) -> Result<Value, String> {
    type InstalledCache =
        std::collections::HashMap<Option<String>, (std::time::Instant, Vec<String>, Vec<String>)>;
    static SEEN: std::sync::Mutex<Option<InstalledCache>> = std::sync::Mutex::new(None);
    let commands: Vec<String> = list
        .iter()
        .filter_map(|a| a["run"][0].as_str().map(str::to_owned))
        .collect();
    let cached = SEEN.lock().ok().and_then(|s| {
        s.as_ref()?
            .get(&on)
            .filter(|(at, checked, _)| at.elapsed().as_secs() < 60 && checked == &commands)
            .map(|(_, _, v)| v.clone())
    });
    let have = if let Some(cached) = cached {
        cached
    } else {
        let found = crate::workspace::programs::installed(&commands, on.as_deref())?;
        if let Ok(mut s) = SEEN.lock() {
            s.get_or_insert_with(std::collections::HashMap::new).insert(
                on.clone(),
                (std::time::Instant::now(), commands, found.clone()),
            );
        }
        found
    };
    Ok(Value::Array(
        list.into_iter()
            .map(|mut a| {
                let run = a["run"][0].as_str().unwrap_or_default().to_owned();
                a["installed"] = json!(have.contains(&run));
                a
            })
            .collect(),
    ))
}

fn exec_future(
    command: String,
    args: Vec<String>,
    cwd: Option<String>,
    on: Option<String>,
    limit: Duration,
) -> impl std::future::Future<Output = Result<HostValue, HostError>> + Send {
    worker("the command was lost", move || {
        let crate::core::exec::Output {
            code,
            stdout,
            stderr,
        } = crate::core::exec::run(&command, &args, cwd, on.as_deref(), limit)?;
        Ok(HostObject::new()
            .field("code", code as f64)
            .field("stdout", stdout)
            .field("stderr", stderr)
            .into())
    })
}

pub(super) fn bind(module: HostModule, checking: bool) -> HostModule {
    module
        .async_function("exec", move |a| {
            let command = a.string(0)?.to_owned();
            if checking {
                tracing::warn!("check: mod exec'd `{command}`; the child runs for real");
            }
            Ok(exec_future(
                command,
                strings(a.get(1)),
                opt_str(a.get(2), "cwd"),
                opt_str(a.get(2), "on"),
                exec_limit(a.get(2))?,
            ))
        })
        .async_function("readTextFile", |a| {
            let path = a.string(0)?.to_owned();
            let on = opt_str(a.get(1), "on");
            let read = previews::read_text(on, path);
            Ok(async move {
                let text = read
                    .recv()
                    .await
                    .map_err(|e| HostError::new(e.to_string()))?
                    .map_err(HostError::new)?;
                Ok(text.map(HostValue::from).unwrap_or(HostValue::Null))
            })
        })
        .async_function("writeTextFile", move |a| {
            let expected = a.get(2).and_then(HostValue::as_str).map(str::to_owned);
            let path = a.string(0)?.to_owned();
            if checking {
                tracing::warn!("check: mod wrote `{path}`; the write lands for real");
            }
            let text = a.string(1)?.to_owned();
            Ok(worker("the write was lost", move || {
                crate::workspace::text::write_in_namespace(
                    std::path::Path::new(&path),
                    &text,
                    expected.as_deref(),
                    crate::platform::wsl::active(),
                )?;
                Ok(HostValue::Null)
            }))
        })
        .async_function("hc", move |a| {
            if checking {
                tracing::warn!("check: mod called hc; it runs for real");
            }
            Ok(exec_future(
                "hc".into(),
                strings(a.get(0)),
                None,
                None,
                EXEC_LIMIT,
            ))
        })
        .function("checking", move |_| Ok(HostValue::Bool(checking)))
        .async_function("knownAgents", |a| {
            let on = opt_str(a.get(0), "on");
            // The table is loaded on the window thread; workers have only defaults.
            let list = crate::workspace::programs::startable();
            Ok(worker("the agent check was lost", move || {
                Ok(to_host(&known_agents(on, list)?))
            }))
        })
        .cancellable_async_function("watchFolder", HostValue::Array(vec![]), |a| {
            let path = a.string(0)?.to_owned();
            let executor = if crate::platform::wsl::active().is_some() {
                Some(
                    herdr_shell::with_current_app(|cx| cx.background_executor().clone())
                        .ok_or_else(|| HostError::new("no app to watch folders"))?,
                )
            } else {
                None
            };
            Ok(async move {
                let watch = crate::workspace::watch::next_change(path);
                let result = match executor {
                    Some(executor) => executor.spawn(watch).await,
                    None => watch.await,
                };
                result.map(|v| to_host(&json!(v))).map_err(HostError::new)
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_timeout_defaults_caps_and_rejects_invalid_values() {
        assert_eq!(exec_limit(None).unwrap(), EXEC_LIMIT);
        assert_eq!(
            exec_limit(Some(
                &HostObject::new().field("timeout", HostValue::Null).into()
            ))
            .unwrap(),
            EXEC_LIMIT
        );
        let options = |ms| HostObject::new().field("timeout", ms).into();
        assert_eq!(
            exec_limit(Some(&options(1250.0))).unwrap(),
            Duration::from_millis(1250)
        );
        assert_eq!(exec_limit(Some(&options(900_000.0))).unwrap(), EXEC_MAX);
        for ms in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(exec_limit(Some(&options(ms))).is_err());
        }
        assert!(exec_limit(Some(&HostObject::new().field("timeout", "30").into())).is_err());
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn exec_returns_real_output_and_errors_under_the_test_scheduler(
        _cx: &mut gpui::TestAppContext,
    ) {
        let result = exec_future(
            "sh".into(),
            vec!["-c".into(), "printf out; printf err >&2; exit 7".into()],
            None,
            None,
            EXEC_LIMIT,
        )
        .await
        .unwrap();
        assert!(matches!(result.get("code"), Some(HostValue::Number(7.0))));
        assert!(matches!(result.get("stdout"), Some(HostValue::Str(s)) if s == "out"));
        assert!(matches!(result.get("stderr"), Some(HostValue::Str(s)) if s == "err"));
        assert!(
            exec_future(
                "herdr_test_missing_command_638".into(),
                vec![],
                None,
                None,
                EXEC_LIMIT
            )
            .await
            .is_err()
        );
        let error = exec_future(
            "sh".into(),
            vec!["-c".into(), "sleep 0.15; printf late".into()],
            None,
            None,
            Duration::from_millis(30),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("0.03 s"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn known_agents_uses_snapshot_and_refreshes_changed_commands() {
        let snapshot = vec![json!({"key": "claude", "run": ["herdr_issue57_not_installed"]})];
        let first = std::thread::spawn(move || known_agents(None, snapshot))
            .join()
            .unwrap()
            .unwrap();
        assert_eq!(first[0]["run"], json!(["herdr_issue57_not_installed"]));
        assert_eq!(first[0]["installed"], false);
        let snapshot = vec![
            json!({"key": "claude", "run": ["printf"]}),
            json!({"key": "claude-alt", "run": ["printf"]}),
        ];
        let next = std::thread::spawn(move || known_agents(None, snapshot))
            .join()
            .unwrap()
            .unwrap();
        assert_eq!(next.as_array().unwrap().len(), 2);
        assert_eq!(next[0]["installed"], true);
        assert_eq!(next[1]["key"], "claude-alt");
        assert_eq!(next[1]["installed"], true);
    }
}
