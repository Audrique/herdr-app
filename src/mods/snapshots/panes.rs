use super::{SNAPSHOT, Snapshot, bump_revision, publish, to_host};
use crate::terminal::{SWAP, TerminalView};
use herdr_shell::{HostError, HostValue};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    static PANE_VIEWS: RefCell<HashMap<String, gpui::WeakEntity<TerminalView>>> = RefCell::new(HashMap::new());
}

pub fn panes_scrolled() {
    bump_revision("panes");
}

pub fn track_pane_view(pane: String, view: &gpui::Entity<TerminalView>) {
    PANE_VIEWS.with_borrow_mut(|views| {
        views.insert(pane, view.downgrade());
    });
}

pub fn untrack_pane_view(pane: &str) {
    PANE_VIEWS.with_borrow_mut(|views| {
        views.remove(pane);
    });
}

pub fn publish_program_backgrounds(backgrounds: HashMap<String, crate::terminal::vt::Rgb>) -> bool {
    publish("panes", |s| {
        if s.program_backgrounds == backgrounds {
            return false;
        }
        s.program_backgrounds = backgrounds;
        true
    })
}

pub fn publish_pane_program_background(
    pane: &str,
    color: Option<crate::terminal::vt::Rgb>,
) -> bool {
    publish("panes", |s| {
        if s.program_backgrounds.get(pane).copied() == color {
            return false;
        }
        if let Some(color) = color {
            s.program_backgrounds.insert(pane.to_owned(), color);
        } else {
            s.program_backgrounds.remove(pane);
        }
        true
    })
}

pub(super) fn describe(snapshot: &Snapshot) -> HostValue {
    // Output and resizing change these numbers without invalidating mods.
    let mut panes = snapshot.panes.clone();
    for pane in panes.as_array_mut().into_iter().flatten() {
        let id = pane["pane"].as_str().unwrap_or_default();
        let background = snapshot
            .program_backgrounds
            .get(id)
            .map(|&crate::terminal::vt::Rgb(r, g, b)| format!("#{r:02x}{g:02x}{b:02x}"));
        pane["program_background"] = json!(background);
    }
    herdr_shell::with_current_app(|cx| {
        PANE_VIEWS.with_borrow(|views| {
            for pane in panes.as_array_mut().into_iter().flatten() {
                let id = pane["pane"].as_str().unwrap_or_default();
                let lookup = |slot: &str| views.get(slot).and_then(|view| view.upgrade());
                let Some(view) = lookup(&format!("{id}{SWAP}")).or_else(|| lookup(id)) else {
                    continue;
                };
                let view = view.read(cx);
                // The replacement's viewport belongs to a different terminal.
                if pane["terminal"].as_str() == Some(view.address.as_str())
                    && let Some(bounds) = view.viewport()
                {
                    pane["viewport"] = json!({
                        "left": f32::from(bounds.left()),
                        "top": f32::from(bounds.top()),
                        "right": f32::from(bounds.right()),
                        "bottom": f32::from(bounds.bottom()),
                    });
                }
                pane["scroll"] = view
                    .scroll_metrics()
                    .map(|m| m.json())
                    .unwrap_or(Value::Null);
            }
        });
    });
    to_host(&panes)
}

pub(super) fn terminal_rows(args: &herdr_shell::HostArguments) -> herdr_shell::HostResult {
    let terminal = args.string(0)?;
    let from =
        u64::try_from(args.integer(1)?).map_err(|_| HostError::new("from must be nonnegative"))?;
    let count =
        u64::try_from(args.integer(2)?).map_err(|_| HostError::new("count must be nonnegative"))?;
    let rows = herdr_shell::with_current(|window, cx| {
        SNAPSHOT.with_borrow(|snapshot| {
            let own_pane = snapshot
                .panes
                .as_array()
                .into_iter()
                .flatten()
                .find(|p| p["terminal"].as_str() == Some(terminal))
                .and_then(|p| p["pane"].as_str());
            PANE_VIEWS.with_borrow(|views| {
                views
                    .iter()
                    .filter_map(|(pane, view)| {
                        let view = view.upgrade()?;
                        let view = view.read(cx);
                        (view.address == terminal).then_some((pane, view))
                    })
                    .max_by_key(|(pane, view)| {
                        view.display_priority(window, cx, own_pane == Some(pane.as_str()))
                    })
                    .map(|(_, view)| view.text_rows(from, count))
            })
        })
    })
    .flatten();

    let Some(rows) = rows else {
        return Ok(HostValue::Null);
    };
    let rows_value = rows
        .rows
        .into_iter()
        .map(|row| {
            HostValue::Object(vec![
                (
                    "cells".into(),
                    HostValue::Array(
                        row.cells
                            .into_iter()
                            .map(|cell| {
                                HostValue::Object(vec![
                                    ("text".into(), HostValue::Str(cell.text)),
                                    ("wide".into(), HostValue::Bool(cell.wide)),
                                ])
                            })
                            .collect(),
                    ),
                ),
                ("wrapped".into(), HostValue::Bool(row.wrapped)),
            ])
        })
        .collect();
    Ok(HostValue::Object(vec![
        ("total".into(), HostValue::Number(rows.total as f64)),
        ("rows".into(), HostValue::Array(rows_value)),
    ]))
}
