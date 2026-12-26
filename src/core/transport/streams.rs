use super::{AUTOMATIC_INPUT, CLOSE, CREDIT, Core, DATA, FACTS, FOCUS, RESIZE};
use anyhow::{Result, anyhow};
use serde_json::{Value, json};

pub enum Stream {
    Data(Vec<u8>),
    SizeControl {
        cols: u16,
        rows: u16,
        leads: bool,
    },
    /// The core ended the stream; the payload says why (e.g. the program exited).
    Closed(Value),
    /// The connection to the core dropped. The program is most likely still
    /// running (cores restart and their programs survive), so reattach later.
    Lost,
}

pub struct Attached {
    pub size_control: bool,
    pub channel: u32,
    pub stream: async_channel::Receiver<Stream>,
    pub terminal: Value,
}

fn channel_of(result: &Value) -> Result<u32> {
    result["channel"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n != 0)
        .ok_or_else(|| anyhow!("core returned an invalid stream channel"))
}

impl Core {
    fn register_stream(
        &self,
        channel: u32,
        automatic_input: bool,
    ) -> async_channel::Receiver<Stream> {
        let (tx, rx) = async_channel::unbounded();
        let mut routes = self.routes.lock().unwrap();
        // CLOSE can arrive between the RPC reply and registration. Drain early data
        // in order but never replace a closed route with a live sender.
        let mut closed = routes.closed;
        for frame in routes.early.remove(&channel).unwrap_or_default() {
            closed |= matches!(frame, Stream::Closed(_) | Stream::Lost);
            let _ = tx.try_send(frame);
        }
        if !closed {
            routes.streams.insert(channel, tx);
            if automatic_input {
                routes.automatic_input.insert(channel);
            }
        }
        rx
    }
    /// One subscription includes local and forwarded remote events.
    /// The event stream, and its snapshot (`seq`, `terminals`) to apply it to.
    pub(in crate::core) fn subscribe(
        &self,
    ) -> Result<(u32, async_channel::Receiver<Stream>, Value)> {
        let result = self.call("events.subscribe", json!({}))?;

        let channel = channel_of(&result)?;
        let rx = self.register_stream(channel, false);
        if !rx.is_closed() {
            self.credit(channel, 1024 * 1024);
        }
        Ok((channel, rx, result))
    }

    pub fn supports_size_control(&self) -> bool {
        self.hello["features"]
            .as_array()
            .is_some_and(|features| features.iter().any(|f| f == "size_control"))
    }

    pub fn attach(
        &self,
        terminal: &str,
        cols: u16,
        rows: u16,
        display: Value,
        resumed: bool,
    ) -> Result<Attached> {
        let size_control = self.supports_size_control();
        let mut params = json!({"terminal": terminal, "cols": cols, "rows": rows, "history": 2000, "display": display});
        if size_control {
            params["size_control"] = true.into();
            params["resumed"] = resumed.into();
        }
        let mut result = self.call("terminal.attach", params.clone())?;
        let mut channel = channel_of(&result)?;
        if size_control && resumed && result["size_control"] != true {
            // The fallback paint may use another viewer's grid. Claim before
            // replay and keep a viewer attached while making the switch.
            params["resumed"] = false.into();
            params["size_control"] = false.into();
            let active = self.call("terminal.attach", params.clone());
            self.detach(channel);
            result = active?;
            channel = channel_of(&result)?;
        }

        let automatic_input = self.hello["features"]
            .as_array()
            .is_some_and(|features| features.iter().any(|f| f == "automatic_input"))
            && result["automatic_input"] == true;
        let rx = self.register_stream(channel, automatic_input);
        Ok(Attached {
            channel,
            stream: rx,
            terminal: result["terminal"].clone(),
            size_control: params["size_control"] == true && result["size_control"] == true,
        })
    }

    pub fn input(&self, channel: u32, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.send(channel, DATA, bytes);
        }
    }

    /// Terminal-engine replies are not typing. Older paths require legacy DATA.
    pub fn automatic_input(&self, channel: u32, bytes: &[u8]) {
        if !bytes.is_empty() {
            let kind = if self
                .routes
                .lock()
                .unwrap()
                .automatic_input
                .contains(&channel)
            {
                AUTOMATIC_INPUT
            } else {
                DATA
            };
            self.send(channel, kind, bytes);
        }
    }

    pub fn credit(&self, channel: u32, n: usize) {
        self.send(channel, CREDIT, &(n as u32).to_le_bytes());
    }

    pub fn resize(&self, channel: u32, cols: u16, rows: u16) {
        let mut p = cols.to_le_bytes().to_vec();
        p.extend(rows.to_le_bytes());
        self.send(channel, RESIZE, &p);
    }

    /// This viewer's display facts changed (colors, cell size): the core
    /// answers the program's queries with them.
    pub fn facts(&self, channel: u32, display: &Value) {
        self.send(channel, FACTS, display.to_string().as_bytes());
    }

    pub fn focus(&self, channel: u32, focused: bool) {
        self.send(channel, FOCUS, &[focused as u8]);
    }

    pub fn detach(&self, channel: u32) {
        let mut routes = self.routes.lock().unwrap();
        if let Some(stream) = routes.streams.get(&channel) {
            stream.close();
        } else if !routes.closed
            && !routes
                .early
                .remove(&channel)
                .is_some_and(|items| items.iter().any(|item| matches!(item, Stream::Closed(_))))
        {
            // Discard frames already on the wire until CLOSE acknowledges the detach.
            let (discard, _) = async_channel::bounded(1);
            routes.streams.insert(channel, discard);
        }
        routes.automatic_input.remove(&channel);
        drop(routes);
        self.send(channel, CLOSE, &[]);
    }
}
