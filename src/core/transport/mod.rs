//! Each Core owns one framed connection. A single reader routes RPC replies and streams.
mod connect;
mod streams;
pub use connect::ConnectError;
pub use streams::{Attached, Stream};

#[cfg(test)]
mod fixtures;
#[cfg(test)]
pub use fixtures::{offline, with_test_rpc};
#[cfg(test)]
mod tests;

use super::RpcError;
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

const HEADER: usize = 9;
const DATA: u8 = 0;
const CREDIT: u8 = 1;
const CLOSE: u8 = 2;
const RESIZE: u8 = 3;
const FOCUS: u8 = 4;
const FACTS: u8 = 5;
const AUTOMATIC_INPUT: u8 = 6;
const SIZE_CONTROL: u8 = 7;

#[derive(Default)]
struct Routes {
    closed: bool,
    automatic_input: HashSet<u32>,
    replies: HashMap<u64, mpsc::Sender<Result<Value, Value>>>,
    streams: HashMap<u32, async_channel::Sender<Stream>>,
    /// Frames for a channel whose attach reply hasn't been handled yet.
    early: HashMap<u32, Vec<Stream>>,
}

pub struct Core {
    /// What the core said when we connected (generation, version, methods).
    pub hello: Value,
    /// Frames for the writer thread: a core that stops reading never blocks the caller (the UI).
    writer: mpsc::Sender<Vec<u8>>,
    routes: Arc<Mutex<Routes>>,
    next_id: AtomicU64,
    connection: Option<connect::Connection>,
}

fn encode(channel: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + payload.len());
    out.extend_from_slice(&channel.to_le_bytes());
    out.push(kind);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

fn read_frame(r: &mut impl Read) -> Option<(u32, u8, Vec<u8>)> {
    let mut h = [0u8; HEADER];
    r.read_exact(&mut h).ok()?;
    let channel = u32::from_le_bytes(h[0..4].try_into().unwrap());
    let len = u32::from_le_bytes(h[5..9].try_into().unwrap()) as usize;
    let mut payload = vec![0; len];
    r.read_exact(&mut payload).ok()?;
    Some((channel, h[4], payload))
}

impl Routes {
    fn receive(&mut self, channel: u32, kind: u8, payload: Vec<u8>) {
        if channel == 0 {
            let Ok(msg) = serde_json::from_slice::<Value>(&payload) else {
                return;
            };
            let Some(id) = msg.get("id").and_then(Value::as_u64) else {
                return;
            };
            if let Some(tx) = self.replies.remove(&id) {
                let _ = tx.send(match msg.get("error") {
                    Some(e) => Err(e.clone()),
                    None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
                });
            }
            return;
        }
        let item = match kind {
            DATA => Stream::Data(payload),
            SIZE_CONTROL if let [c0, c1, r0, r1, flags] = payload.as_slice() => {
                Stream::SizeControl {
                    cols: u16::from_le_bytes([*c0, *c1]),
                    rows: u16::from_le_bytes([*r0, *r1]),
                    leads: flags & 1 != 0,
                }
            }
            CLOSE => Stream::Closed(serde_json::from_slice(&payload).unwrap_or(Value::Null)),
            _ => return,
        };
        let closing = matches!(item, Stream::Closed(_));
        match self.streams.get(&channel) {
            Some(tx) => {
                let _ = tx.try_send(item);
            }
            None => self.early.entry(channel).or_default().push(item),
        }
        if closing {
            self.automatic_input.remove(&channel);
            self.streams.remove(&channel);
        }
    }

    fn disconnect(&mut self) {
        self.closed = true;
        self.automatic_input.clear();
        for (_, tx) in self.streams.drain() {
            let _ = tx.try_send(Stream::Lost);
        }
        for (_, tx) in self.replies.drain() {
            let _ = tx.send(Err(json!({"message": "lost the core"})));
        }
    }
}

impl Core {
    pub async fn closed(&self) {
        match &self.connection {
            Some(connection) => connection.closed().await,
            None => std::future::pending().await,
        }
    }
    fn send(&self, channel: u32, kind: u8, payload: &[u8]) {
        let _ = self.writer.send(encode(channel, kind, payload));
    }

    pub fn call(&self, method: &str, params: Value) -> Result<Value> {
        self.call_timeout(method, params, Duration::from_secs(10))
    }

    pub fn call_timeout(&self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        {
            let mut routes = self.routes.lock().unwrap();
            if routes.closed {
                bail!("{method}: lost the core");
            }
            routes.replies.insert(id, tx);
        }
        let req = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.send(0, DATA, req.to_string().as_bytes());
        match rx.recv_timeout(timeout) {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err(anyhow::Error::new(RpcError(e)).context(method.to_owned())),
            Err(_) => {
                self.routes.lock().unwrap().replies.remove(&id);
                Err(anyhow!("{method}: no reply from core"))
            }
        }
    }

    pub fn kill(&self, address: &str) -> Result<()> {
        self.call("terminal.kill", json!({"terminal": address}))?;
        Ok(())
    }

    /// Starts a local or remote terminal and returns its Core address (`tN`).
    pub fn run(
        &self,
        argv: Vec<String>,
        cwd: Option<String>,
        labels: Value,
        on: Option<&str>,
        size: Option<(u16, u16)>,
        display: Value,
    ) -> Result<String> {
        let env =
            json!({"TERM": "xterm-256color", "COLORTERM": "truecolor", "TERM_PROGRAM": "herdr"});
        let mut params = json!({"argv": argv, "cwd": cwd, "env": env, "labels": labels, "on": on, "keep": true, "display": display});
        // Released cores ignore unknown parameters, including when forwarding to another machine.
        if let Some((cols, rows)) = size {
            params["size"] = json!({"cols": cols, "rows": rows});
        }
        let r = self.call("terminal.run", params)?;
        r.get("address")
            .and_then(Value::as_str)
            .filter(|address| !address.trim().is_empty())
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("terminal.run returned no address"))
    }
}
