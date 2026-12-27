pub(in crate::terminal) mod clipboard;
pub(in crate::terminal) mod paths;

use crate::terminal::{TerminalEvent, TerminalView};
use gpui::*;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// A live macOS screenshot thumbnail, dropped before it saved.
///
/// macOS writes such an image into a private `NSIRD_*` directory under
/// `TemporaryItems` and grants read access to it only to the app that received
/// the drop, and only until the thumbnail saves.
pub(in crate::terminal) fn is_temporary_screenshot(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    path.ancestors().skip(1).any(|directory| {
        directory
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("NSIRD_"))
            && directory
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|name| name == "TemporaryItems")
    })
}

/// Whether these bytes are an image the pane can open.
fn is_image_bytes(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.starts_with(&[0xff, 0xd8, 0xff])
}

/// Copies a live screenshot thumbnail somewhere a pane can read, and pastes
/// that path instead.
///
/// macOS gives read access to the thumbnail's temporary file only to the app
/// that received the drop; a pane's processes are children of the Herdr
/// daemon, not of this app, so they cannot open it, and the file is gone
/// within seconds. This app can read it now, so it copies the bytes into the
/// temp directory and the pane gets a path that stays readable.
pub(in crate::terminal) fn stage_temporary_screenshot(paths: &[PathBuf]) -> Option<Vec<PathBuf>> {
    let [path] = paths else {
        return None;
    };
    if !is_temporary_screenshot(path) {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if !is_image_bytes(&bytes) {
        return None;
    }
    let directory = std::env::temp_dir().join("herdr-drops");
    std::fs::create_dir_all(&directory).ok()?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis();
    let name = path.file_name()?.to_str()?;
    let staged = directory.join(format!("{stamp}-{name}"));
    std::fs::write(&staged, &bytes).ok()?;
    Some(vec![staged])
}

/// The clipboard's image saved to a file of its own, for its path to be pasted.
/// `hc put --json`'s answer: the path there, or why it refused (on stderr).
pub(in crate::terminal) fn put_answer(stdout: &[u8], stderr: &[u8]) -> Result<String, String> {
    let json = |b: &[u8]| serde_json::from_slice::<serde_json::Value>(b).unwrap_or_default();
    if let Some(path) = json(stdout)["path"].as_str() {
        return Ok(path.to_owned());
    }
    if let Some(why) = json(stderr)["error"]["message"].as_str() {
        return Err(why.to_owned());
    }
    let text = String::from_utf8_lossy(stderr).trim().to_owned();
    Err(if text.is_empty() {
        "hc put gave no path".to_owned()
    } else {
        text
    })
}

pub(in crate::terminal) fn refusal_notice(
    refused: &[(String, String)],
) -> Option<(String, String)> {
    match refused {
        [] => None,
        [(name, why)] => Some((format!("Couldn't send {name}"), why.clone())),
        many => {
            let mut why: Vec<&str> = many.iter().map(|(_, w)| w.as_str()).collect();
            why.dedup();
            Some((
                format!("Couldn't send {} files", many.len()),
                why.join("; "),
            ))
        }
    }
}

impl TerminalView {
    fn paste_paths(&self, paths: impl IntoIterator<Item = String>, cx: &mut Context<Self>) {
        // Inside WSL the shell is a Unix one, whatever the window runs on.
        let local_windows = cfg!(windows) && crate::platform::wsl::active().is_none();
        match paths::quote_paths(paths, &self.address, local_windows) {
            Ok(text) => {
                let bytes = self.grid.borrow().vt.paste_bytes(&text);
                self.send(&bytes);
            }
            Err(body) => cx.emit(TerminalEvent::DropUnavailable(body)),
        }
    }

    pub(in crate::terminal) fn dropped_from_mod(
        &mut self,
        paths: &herdr_shell::DraggedPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match paths::same_machine(paths, &self.address) {
            Ok(same) => {
                self.focus.focus(window, cx);
                if same {
                    self.paste_paths(paths.paths.clone(), cx);
                } else {
                    self.dropped(paths.paths.iter().map(PathBuf::from).collect(), cx);
                }
            }
            Err(body) => cx.emit(TerminalEvent::DropUnavailable(body)),
        }
    }

    /// Files dropped on the terminal: their paths typed in, quoted, as a paste
    /// (agents read a dropped image that way). A terminal on another machine
    /// gets each file copied there first (`hc put`), and its path there.
    pub(in crate::terminal) fn dropped(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if !self.address.contains('/') {
            let paths = stage_temporary_screenshot(&paths).unwrap_or(paths);
            if crate::platform::wsl::active().is_none() {
                return self
                    .paste_paths(paths.iter().map(|p| p.to_string_lossy().into_owned()), cx);
            }
            // Guest paths: the shell is inside the distribution, and wslpath
            // spawns a process, so convert off the UI thread.
            cx.spawn(async move |this, cx| {
                let paths = cx
                    .background_executor()
                    .spawn(async move {
                        paths
                            .iter()
                            .map(|p| crate::platform::wsl::linux_path_if_active(p))
                            .collect::<Result<Vec<_>, _>>()
                    })
                    .await;
                let _ = this.update(cx, |this, cx| match paths {
                    Ok(paths) => this.paste_paths(paths, cx),
                    Err(e) => tracing::warn!("cannot paste dropped paths: {e}"),
                });
            })
            .detach();
            return;
        }
        self.put_there(paths, false, cx);
    }

    /// Copies files to this terminal's machine (`hc put`) and pastes their
    /// paths there; `copies`: the local files were only for sending.
    pub(in crate::terminal) fn put_there(
        &self,
        paths: Vec<std::path::PathBuf>,
        copies: bool,
        cx: &mut Context<Self>,
    ) {
        if let Err(body) = paths::validate_upload(&paths) {
            return cx.emit(TerminalEvent::DropUnavailable(body));
        }
        let addr = self.address.clone();
        static SENDS: AtomicU64 = AtomicU64::new(0);
        let send = SENDS.fetch_add(1, Ordering::Relaxed);
        let label = match (copies, paths.len()) {
            (true, _) => "Sending image…",
            (false, 1) => "Sending file…",
            _ => "Sending files…",
        };
        let done = Rc::new(Cell::new(false));
        let shown = done.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            if !shown.get() {
                let _ = this.update(cx, |this, cx| {
                    this.sending.push((send, label));
                    cx.notify();
                });
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let (there, refused) = cx
                .background_executor()
                .spawn(async move {
                    let (mut there, mut refused) = (Vec::new(), Vec::new());
                    for p in &paths {
                        let name = || {
                            if copies {
                                "the pasted image".to_owned()
                            } else {
                                p.file_name()
                                    .unwrap_or(p.as_os_str())
                                    .to_string_lossy()
                                    .into_owned()
                            }
                        };
                        if let Some(why) = paths::upload_refusal(p) {
                            refused.push((name(), why.to_owned()));
                            continue;
                        }
                        let path = match crate::platform::wsl::linux_path_if_active(p) {
                            Ok(path) => path,
                            Err(e) => {
                                tracing::warn!("cannot send dropped path: {e}");
                                refused.push((name(), e));
                                continue;
                            }
                        };
                        let out = crate::core::executable::command()
                            .args(["put", "--json", &addr])
                            .arg(path)
                            .output();
                        if copies {
                            let _ = std::fs::remove_file(p);
                        }
                        match out
                            .map_err(|e| e.to_string())
                            .and_then(|o| put_answer(&o.stdout, &o.stderr))
                        {
                            Ok(path) => there.push(path),
                            Err(why) => refused.push((name(), why)),
                        }
                    }
                    (there, refused)
                })
                .await;
            // A closed pane is gone here: its paths go nowhere.
            let _ = this.update(cx, |this, cx| {
                done.set(true);
                this.sending.retain(|(s, _)| *s != send);
                cx.notify();
                if !there.is_empty() {
                    this.paste_paths(there, cx);
                }
                if let Some((title, body)) = refusal_notice(&refused) {
                    cx.emit(TerminalEvent::TransferFailed { title, body });
                }
            });
        })
        .detach();
    }
}
