//! Core reports, per-screen attention and the seen turn shared by all clients.
#[cfg(test)]
mod tests;

use crate::{Model, now_ms};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    Blocked,
    Done,
}

/// Declaration order is attention priority for a tab or space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Idle,
    Working,
    Done,
    Blocked,
}

impl Status {
    fn reported(word: &str) -> Self {
        match word {
            "working" => Self::Working,
            "blocked" | "error" => Self::Blocked,
            _ => Self::Idle,
        }
    }
}

#[derive(Default)]
pub struct AgentReport<'a> {
    pub word: Option<&'a str>,
    pub app: Option<&'a str>,
    pub turn: u64,
    pub seen_turn: Option<u64>,
    pub child: bool,
}

#[derive(Default)]
pub struct ActivityChange {
    pub changed: bool,
    pub alert: Option<Alert>,
}

#[derive(Clone, Debug, Default)]
pub struct Agent {
    // The saved view matches an exact report word even when two words have the same status.
    pub(crate) word: Option<String>,
    pub(crate) seen: bool,
    pub app: Option<String>,
    pub turn: u64,
    pub(crate) seen_turn: Option<u64>,
    pub seq: u64,
    pub(crate) since: u64,
}

impl Agent {
    pub fn status(&self) -> Option<Status> {
        let reported = Status::reported(self.word.as_deref()?);
        let unseen = self.seen_turn.map_or(!self.seen, |seen| self.turn > seen);
        Some(if reported == Status::Idle && unseen {
            Status::Done
        } else {
            reported
        })
    }

    fn observe(&mut self, report: AgentReport<'_>, looking: bool, seq: &mut u64) -> ActivityChange {
        let mut change = ActivityChange::default();
        if let Some(app) = report.app
            && self.app.as_deref() != Some(app)
        {
            self.app = Some(app.to_owned());
            change.changed = true;
        }
        let turns = (report.turn, report.seen_turn);
        change.changed |= (self.turn, self.seen_turn) != turns;
        (self.turn, self.seen_turn) = turns;
        if self.word.as_deref() == report.word {
            return change;
        }

        let old = self.word.as_deref().map(Status::reported);
        let new = report.word.map(Status::reported);
        match new {
            Some(Status::Blocked | Status::Working) => {
                self.seen = true;
                if new == Some(Status::Blocked) && old != new {
                    change.alert = Some(Alert::Blocked);
                }
            }
            Some(Status::Idle) if matches!(old, Some(Status::Blocked | Status::Working)) => {
                self.seen = looking;
                if !looking {
                    change.alert = Some(Alert::Done);
                }
            }
            _ => {}
        }
        self.word = report.word.map(str::to_owned);
        *seq += 1;
        self.seq = *seq;
        self.since = now_ms();
        change.changed = true;
        change
    }
}

impl Model {
    pub fn agent(&self, address: &str) -> Option<&Agent> {
        self.agents.get(address)
    }

    pub fn status(&self, address: &str) -> Option<Status> {
        self.agent(address)?.status()
    }

    pub fn observe_agent(
        &mut self,
        address: &str,
        report: AgentReport<'_>,
        looking: bool,
    ) -> ActivityChange {
        let child = report.child;
        let agent = match self.agents.get_mut(address) {
            Some(agent) => agent,
            None => self
                .agents
                .entry(address.to_owned())
                .or_insert_with(|| Agent {
                    seen: true,
                    ..Default::default()
                }),
        };
        let mut change = agent.observe(report, looking, &mut self.seq);
        // Only a parent in one of our panes rings. Unchanged reports never search the layout.
        if change.alert.is_some() && (child || self.terminal_location(address).is_none()) {
            change.alert = None;
        }
        change
    }

    pub fn mark_seen(&mut self, address: &str) {
        if let Some(a) = self.agents.get_mut(address) {
            a.seen = true;
        }
    }

    /// Optimistically raise the shared seen label before Core's round trip.
    pub fn share_seen_turn(&mut self, address: &str) -> Option<u64> {
        let a = self.agents.get_mut(address)?;
        if a.word.is_none() || a.seen_turn.is_some_and(|s| s >= a.turn) {
            return None;
        }
        a.seen_turn = Some(a.turn);
        Some(a.turn)
    }
}

#[derive(Default)]
pub struct TabActivity {
    pub status: Option<Status>,
    pub changed_at: Option<u64>,
    pub working_since: Option<u64>,
}

impl TabActivity {
    pub fn record(&mut self, agent: &Agent) -> Option<Status> {
        let status = agent.status();
        self.status = self.status.max(status);
        if agent.since != 0 {
            self.changed_at = self.changed_at.max(Some(agent.since));
            if status == Some(Status::Working) {
                self.working_since =
                    Some(self.working_since.unwrap_or(agent.since).min(agent.since));
            }
        }
        status
    }
}
