//! One Core listing feeds the window's live records and the mod-facing terminal list.
use crate::core::events::TerminalRecords;
use crate::model::AgentReport;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

#[derive(Default)]
pub(in crate::window) struct Inventory {
    /// Core's terminal records by address.
    pub(in crate::window) live: Rc<TerminalRecords>,
    pub(in crate::window) listed_once: bool,
    /// When Herdr started each terminal: a listing already in flight can't know them yet.
    pub(in crate::window) born: RefCell<HashMap<String, Instant>>,
    pub(in crate::window) checking_closed: bool,
    pub(in crate::window) checking_adoptions: HashSet<String>,
}

impl Inventory {
    pub(super) fn replace(&mut self, mut v: Value) -> Value {
        let mut list = v
            .get_mut("terminals")
            .map(Value::take)
            .unwrap_or_else(|| Value::Array(Vec::new()));
        let mut live = TerminalRecords::new();
        for t in list.as_array_mut().into_iter().flatten() {
            let Some(obj) = t.as_object_mut() else {
                continue;
            };
            let report = obj.remove("status").unwrap_or(Value::Null);
            let word = crate::core::events::status_word(&report).clone();
            obj.insert("status".into(), word);
            obj.insert("program".into(), program_of(&report, running_argv(obj)));
            obj.insert("report".into(), report);
            // As the panes show it: a spinning title would change every listing.
            if let Some(title) = obj
                .get("title")
                .and_then(Value::as_str)
                .map(|t| crate::terminal::shown_title(t).into_owned())
            {
                obj.insert("title".into(), title.into());
            }
            if let Some(a) = obj.get("address").and_then(Value::as_str) {
                live.insert(a.to_owned(), Value::Object(obj.clone()));
            }
            obj.remove(crate::core::events::AGENT_SINCE);
        }
        self.live = Rc::new(live);
        list
    }

    pub(in crate::window) fn parents<'a>(
        &'a self,
        address: &'a str,
    ) -> impl Iterator<Item = &'a str> {
        // A malformed listing can contain a cycle.
        std::iter::successors(parent(self.live.get(address)), |id| {
            parent(self.live.get(*id))
        })
        .take(32)
    }
}

fn parent(record: Option<&Value>) -> Option<&str> {
    record?.get("parent")?.as_str().filter(|s| !s.is_empty())
}

pub(in crate::window) fn children_by_parent(live: &TerminalRecords) -> HashMap<&str, Vec<&str>> {
    let mut children = HashMap::<_, Vec<_>>::new();
    for (addr, record) in live {
        if let Some(owner) = parent(Some(record)) {
            children.entry(owner).or_default().push(addr.as_str());
        }
    }
    for siblings in children.values_mut() {
        siblings.sort_unstable();
    }
    children
}

pub(super) fn agent_report(record: &Value, pending: Option<u64>) -> AgentReport<'_> {
    let label = record
        .pointer("/labels/herdr.seen")
        .and_then(Value::as_str)
        .and_then(|s| s.parse().ok());
    AgentReport {
        word: record.get("status").and_then(Value::as_str),
        app: record
            .get("report")
            .and_then(|r| r.get("app"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty()),
        child: parent(Some(record)).is_some(),
        turn: record.get("turn").and_then(Value::as_u64).unwrap_or(0),
        seen_turn: label.max(pending),
    }
}

/// Resolve against the live programs table. A user edit need not trigger another Core listing.
pub(in crate::window) fn program(record: Option<&Value>) -> Value {
    let rec = record.and_then(Value::as_object);
    program_of(
        rec.and_then(|r| r.get("report")).unwrap_or(&Value::Null),
        rec.and_then(running_argv),
    )
}

fn running_argv(rec: &serde_json::Map<String, Value>) -> Option<&Value> {
    rec.get("foreground")
        .and_then(|f| f.get("argv"))
        .filter(|a| a.as_array().is_some_and(|a| !a.is_empty()))
        .or_else(|| rec.get("argv"))
}

fn program_of(report: &Value, argv: Option<&Value>) -> Value {
    let app = report.get("app").and_then(Value::as_str);
    let argv: Vec<String> = argv
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str().map(str::to_owned))
        .collect();
    crate::workspace::programs::of(app, &argv)
}
