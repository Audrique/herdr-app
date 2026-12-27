use super::{opt_str, worker};
use herdr_shell::{HostError, HostModule, HostValue};
use std::path::PathBuf;

enum Picker {
    Files,
    Folder,
}

fn pick(
    kind: Picker,
    options: Option<&HostValue>,
) -> Result<impl std::future::Future<Output = herdr_shell::HostResult> + use<>, HostError> {
    let files = matches!(kind, Picker::Files);
    let prompt = opt_str(options, "prompt").unwrap_or_else(|| "Open".into());
    let multiple = files
        && options
            .and_then(|o| o.get("multiple"))
            .and_then(HostValue::as_bool)
            .unwrap_or(false);
    let picked = herdr_shell::with_current_app(|cx| {
        cx.prompt_for_paths(gpui::PathPromptOptions {
            files,
            directories: !files,
            multiple,
            prompt: Some(prompt.into()),
        })
    })
    .ok_or_else(|| HostError::new("no window to pick from"))?;
    Ok(async move {
        let selected = picked.await;
        match kind {
            Picker::Files => picked_files(
                selected
                    .map_err(|_| HostError::new("the file picker was lost"))?
                    .map_err(|error| HostError::new(error.to_string()))?,
            ),
            Picker::Folder => {
                let Some(path) = selected
                    .ok()
                    .and_then(Result::ok)
                    .flatten()
                    .and_then(|p| p.into_iter().next())
                else {
                    return Ok(HostValue::Null);
                };
                worker("the folder conversion was lost", move || {
                    crate::platform::wsl::linux_path_if_active(&path).map(HostValue::Str)
                })
                .await
            }
        }
    })
}

pub(super) fn bind(module: HostModule) -> HostModule {
    module
        .async_function("pickFolder", |a| pick(Picker::Folder, a.get(0)))
        .async_function("pickFiles", |a| pick(Picker::Files, a.get(0)))
}

fn picked_files(paths: Option<Vec<PathBuf>>) -> herdr_shell::HostResult {
    let Some(paths) = paths.filter(|paths| !paths.is_empty()) else {
        return Ok(HostValue::Null);
    };
    paths
        .into_iter()
        .map(|path| {
            path.into_os_string()
                .into_string()
                .map(HostValue::Str)
                .map_err(|_| HostError::new("a selected file path is not valid UTF-8"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(HostValue::Array)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::mods::from_host;
    use serde_json::json;
    #[test]
    fn picked_files_keep_the_pickers_order_and_cancel_is_null() {
        let picked = picked_files(Some(vec!["/b/2.txt".into(), "/a/1.txt".into()])).unwrap();
        assert_eq!(from_host(&picked), json!(["/b/2.txt", "/a/1.txt"]));
        assert_eq!(picked_files(None).unwrap(), HostValue::Null);
        assert_eq!(picked_files(Some(vec![])).unwrap(), HostValue::Null);
    }

    #[cfg(unix)]
    #[test]
    fn picked_files_rejects_a_path_that_would_name_a_different_file_after_conversion() {
        use std::os::unix::ffi::OsStringExt;

        let exact = "/a/bad-\u{fffd}.txt";
        let invalid = std::ffi::OsString::from_vec(b"/a/bad-\xff.txt".to_vec());
        let picked = picked_files(Some(vec![exact.into()])).unwrap();
        assert_eq!(from_host(&picked), json!([exact]));
        assert!(picked_files(Some(vec![exact.into(), invalid.into()])).is_err());
    }
}
