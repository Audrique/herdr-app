//! One local snapshot followed by local and forwarded remote events.
mod lines;
use super::{Core, Stream};
use async_channel::TryRecvError;
use lines::EventLines;
use serde_json::{Value, json};
use std::collections::HashMap;

/// Retain Core listing order for equal-time agent transitions while indexing by address.
/// Requires serde_json's preserve_order feature.
pub type TerminalRecords = serde_json::Map<String, Value>;

// Keep inferred times separate from the core's raw status_ms exposed by terminals().
pub(crate) const AGENT_SINCE: &str = "agent_since";

pub fn status_word(report: &Value) -> &Value {
    report.get("state").unwrap_or(if report.is_string() {
        report
    } else {
        &Value::Null
    })
}

pub fn agent_since(record: &Value) -> Option<u64> {
    record[AGENT_SINCE]
        .as_u64()
        .or_else(|| record["status_ms"].as_u64())
        .filter(|&ms| ms > 0)
}

struct Subscription {
    channel: u32,
    events: async_channel::Receiver<Stream>,
    lines: EventLines,
}

impl Subscription {
    fn open(core: &Core) -> Option<Self> {
        let (channel, events, snapshot) = core.subscribe().ok()?;
        Some(Self {
            channel,
            events,
            lines: EventLines::new(&snapshot),
        })
    }

    fn drain(&mut self, core: &Core, changes: &mut Changes) -> bool {
        loop {
            match self.events.try_recv() {
                Ok(Stream::Data(bytes)) => {
                    let pushed = self.lines.push(&bytes);
                    changes.refresh_documents |= pushed.docs;
                    changes.relist |= pushed.terminals;
                    core.credit(self.channel, bytes.len());
                }
                Err(TryRecvError::Empty) => return true,
                Ok(Stream::Lost | Stream::Closed(_) | Stream::SizeControl { .. })
                | Err(TryRecvError::Closed) => return false,
            }
        }
    }
}

pub struct Feed {
    subscription: Option<Subscription>,
    known_machines: Value,
    tick: u64,
}

#[derive(Default)]
pub struct Changes {
    pub machines: Option<Value>,
    pub terminals: Option<Value>,
    pub seen: HashMap<String, u64>,
    pub resynced: bool,
    pub refresh_documents: bool,
    pub watching: bool,
    relist: bool,
}

impl Feed {
    /// Start listening before reading the layout so no edit can fall between them.
    pub fn open(core: &Core) -> Self {
        Self {
            subscription: Subscription::open(core),
            known_machines: Value::Null,
            tick: 0,
        }
    }

    pub fn poll(&mut self, core: &Core) -> Changes {
        let mut changes = Changes::default();
        if self.subscription.is_none() {
            self.subscription = Subscription::open(core);
            changes.refresh_documents = self.subscription.is_some();
        }
        if let Some(sub) = &mut self.subscription {
            changes.watching = sub.drain(core, &mut changes);
            (changes.seen, changes.resynced) = sub.lines.take_seen();
            changes.relist |= changes.resynced;
            changes.refresh_documents |= !changes.watching;
        }
        // Machines have no event stream. A renamed machine also changes parent addresses.
        if (changes.relist || self.tick.is_multiple_of(5))
            && let Ok(machines) = core.call("machine.list", json!({}))
        {
            if self.known_machines != machines {
                self.known_machines = machines.clone();
                changes.relist = true;
            }
            changes.machines = Some(machines);
        }
        self.tick = self.tick.wrapping_add(1);
        if changes.relist
            && let Some(sub) = &self.subscription
        {
            changes.terminals = Some(sub.lines.live_for(&core.hello, &self.known_machines));
        }
        if !changes.watching {
            self.subscription = None;
        }
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{offline, with_test_rpc};

    #[test]
    fn offline_is_not_an_empty_terminal_snapshot() {
        let core = offline();
        let changes = Feed::open(&core).poll(&core);
        assert!(changes.terminals.is_none());
        assert!(!changes.watching);
        assert!(!changes.resynced);
    }

    #[test]
    fn dropped_producer_resubscribes_with_a_new_snapshot() {
        let core = with_test_rpc(|q| {
            Some(Ok(match q["method"].as_str().unwrap() {
                "events.subscribe" => {
                    json!({"channel":9,"terminals":[{"state":"live","address":"t1"}]})
                }
                "machine.list" => json!({"machines":[]}),
                other => panic!("unexpected call {other}"),
            }))
        });
        let (_, events) = async_channel::unbounded();
        let mut feed = Feed {
            subscription: Some(Subscription {
                channel: 8,
                events,
                lines: EventLines::default(),
            }),
            known_machines: Value::Null,
            tick: 1,
        };
        let lost = feed.poll(&core);
        assert!(!lost.watching);
        assert!(lost.refresh_documents);
        let fresh = feed.poll(&core);
        assert!(fresh.watching && fresh.resynced && fresh.refresh_documents);
        assert_eq!(fresh.terminals.unwrap()["terminals"][0]["address"], "t1");
        let idle = feed.poll(&core);
        assert!(idle.watching);
        assert!(!idle.resynced && !idle.refresh_documents);
        assert!(idle.terminals.is_none());
    }
}
