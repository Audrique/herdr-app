use super::{Core, Routes, read_frame};
use anyhow::{Context as _, Result, bail};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex, atomic::AtomicU64, mpsc};
use std::time::Duration;

const WSL_HELLO_TIMEOUT: Duration = Duration::from_secs(45);
#[derive(Debug)]
pub struct ConnectError(pub String);

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ConnectError {}

pub(super) fn connect_error(stderr: &str) -> Option<ConnectError> {
    let reply: Value = serde_json::from_str(stderr.trim()).ok()?;
    let error = reply.get("error")?;
    let message = error.get("message")?.as_str()?;
    Some(ConnectError(
        match error
            .get("hint")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            Some(hint) => format!("{message}\n\n{hint}"),
            None => message.to_owned(),
        },
    ))
}

fn read_hello(stdin: &mut impl Write, stdout: &mut impl BufRead) -> Result<Value> {
    stdin.write_all(
        b"{\"jsonrpc\":\"2.0\",\"id\":0,\"method\":\"hello\",\"params\":{\"framed\":true}}\n",
    )?;
    let mut line = String::new();
    stdout.read_line(&mut line)?;
    serde_json::from_str(&line).context("bad hello reply from core")
}

pub(super) struct Connection {
    _process: Process,
    lost: async_channel::Receiver<()>,
}

impl Connection {
    pub(super) async fn closed(&self) {
        let _ = self.lost.recv().await;
    }
}

// Reap the relay even if the handshake or a worker spawn fails.
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Core {
    /// Connects to the user's core (starting it if needed) and switches to framed mode.
    pub fn connect() -> Result<Arc<Core>> {
        let child = crate::core::executable::command()
            .arg("connect")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("cannot run `hc connect`: is herdr-core installed?")?;

        let mut process = Process(child);
        let child = &mut process.0;
        let mut stderr = child.stderr.take().unwrap();
        let (error_tx, errors) = mpsc::channel();
        std::thread::Builder::new()
            .name("hc-stderr".into())
            .spawn(move || {
                let mut captured = Vec::new();
                let mut buffer = [0u8; 4096];
                while let Ok(n) = stderr.read(&mut buffer) {
                    if n == 0 {
                        break;
                    }
                    let _ = std::io::stderr().write_all(&buffer[..n]);
                    captured.extend_from_slice(&buffer[..n.min(65536 - captured.len())]);
                }
                let _ = error_tx.send(String::from_utf8_lossy(&captured).into_owned());
            })?;
        let mut stdin = child.stdin.take().unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let hello = if let Some(distro) = crate::platform::wsl::active() {
            let (send, receive) = mpsc::channel();
            match std::thread::Builder::new().name("hc-wsl-hello".into()).spawn(move || {
                let result = read_hello(&mut stdin, &mut reader).map(|hello| (stdin, reader, hello));
                let _ = send.send(result);
            }) {
                Ok(_) => match receive.recv_timeout(WSL_HELLO_TIMEOUT) {
                    Ok(result) => result,
                    Err(mpsc::RecvTimeoutError::Timeout) => Err(ConnectError(format!(
                        "herdr-core in WSL ({distro}) did not respond within {} seconds. Try again once the distribution is ready.",
                        WSL_HELLO_TIMEOUT.as_secs(),
                    )).into()),
                    Err(error) => Err(error.into()),
                },
                Err(error) => Err(error.into()),
            }
        } else {
            read_hello(&mut stdin, &mut reader).map(|hello| (stdin, reader, hello))
        };
        let (mut stdin, mut reader, hello) = match hello {
            Ok(connected) => connected,
            Err(error) => {
                drop(process);
                if error.is::<ConnectError>() {
                    return Err(error);
                }
                if let Some(error) = connect_error(
                    &errors
                        .recv_timeout(Duration::from_secs(1))
                        .unwrap_or_default(),
                ) {
                    return Err(error.into());
                }
                return Err(error);
            }
        };
        if let Some(err) = hello.get("error") {
            bail!("core refused hello: {err}");
        }

        let (writer, frames) = mpsc::channel::<Vec<u8>>();
        std::thread::Builder::new()
            .name("hc-writer".into())
            .spawn(move || {
                while let Ok(frame) = frames.recv() {
                    if stdin.write_all(&frame).is_err() {
                        break;
                    }
                }
            })?;

        let routes = Arc::new(Mutex::new(Routes::default()));
        let (lost_tx, lost) = async_channel::bounded::<()>(1);
        let core = Arc::new(Core {
            hello: hello.get("result").cloned().unwrap_or(Value::Null),
            writer,
            routes: routes.clone(),
            next_id: AtomicU64::new(1),
            connection: Some(Connection {
                _process: process,
                lost,
            }),
        });
        std::thread::Builder::new()
            .name("hc-reader".into())
            .spawn(move || {
                let _lost_tx = lost_tx;
                while let Some((channel, kind, payload)) = read_frame(&mut reader) {
                    routes.lock().unwrap().receive(channel, kind, payload);
                }
                routes.lock().unwrap().disconnect();
            })?;
        crate::platform::wsl::keep_awake(true);
        Ok(core)
    }
}
