use crate::core::{
    Core,
    events::{Changes, Feed},
    sync,
};
use crate::mods;
use crate::window::AppWindow;
use gpui::{Context, Window};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

fn reconnect_wait(distro: Option<&str>, failures: u32) -> (Duration, Option<String>) {
    match distro {
        Some(distro) => (
            Duration::from_secs(u64::from(failures.saturating_add(1).min(5))),
            (failures >= 3).then(|| format!("Waiting for WSL ({distro})…")),
        ),
        None => (Duration::from_secs(1), None),
    }
}

impl AppWindow {
    pub(in crate::window) fn watch_core(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._tasks.push(cx.spawn_in(window, async move |this, cx| {
            let mut session: Option<(u64, Feed)> = None;
            while let Ok((core, generation)) =
                this.update(cx, |this, _| (this.core.clone(), this.core_generation))
            {
                let mut feed = if let Some((current, feed)) = session.take()
                    && current == generation
                {
                    feed
                } else {
                    let local = core.clone();
                    let (feed, document) = cx
                        .background_executor()
                        .spawn(async move {
                            let feed = Feed::open(&local);
                            let document = sync::round(
                                &local,
                                sync::Work {
                                    machine: String::new(),
                                    version: 0,
                                    write: None,
                                },
                            );
                            (feed, document)
                        })
                        .await;
                    let Ok(current) = this.update_in(cx, |this, window, cx| {
                        if generation != this.core_generation {
                            return false;
                        }
                        this.documents
                            .entry(String::new())
                            .or_default()
                            .connection(true, None, None);
                        this.documents_updated(None, vec![document], window, cx);
                        this.sync_views(window, cx);
                        true
                    }) else {
                        break;
                    };
                    if !current {
                        continue;
                    }
                    feed
                };
                let (feed, changes) = cx
                    .background_executor()
                    .spawn(async move {
                        let changes = feed.poll(&core);
                        (feed, changes)
                    })
                    .await;
                session = Some((generation, feed));
                if this
                    .update_in(cx, |this, window, cx| {
                        if this.core_generation == generation {
                            this.apply_core_changes(changes, window, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
            }
        }));
    }

    fn apply_core_changes(
        &mut self,
        changes: Changes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Changes {
            machines,
            terminals,
            seen,
            resynced,
            watching,
            refresh_documents,
            ..
        } = changes;
        // A fresh snapshot supersedes all pending seen labels.
        if resynced {
            self.shared_activity.written_seen.clear();
        } else {
            self.shared_activity
                .written_seen
                .retain(|addr, write| seen.get(addr).is_none_or(|value| value < write));
        }
        self.documents_watching = watching;
        if watching {
            self.documents
                .entry(String::new())
                .or_default()
                .connection(true, None, None);
        }
        let changed = self.documents_updated(machines, vec![], window, cx);
        match terminals {
            Some(live) => self.terminals_listed(live, window, cx),
            None => self.tend_terminals(false, window, cx),
        }
        if changed {
            self.sync_views(window, cx);
        }
        self.fit_hidden_tabs(window, cx);
        self.flush_documents(refresh_documents, window, cx);
    }

    pub(in crate::window) fn reconnect_on_loss(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._tasks.push(cx.spawn_in(window,async move |this,cx| {
            while let Ok(core)=this.update(cx,|this,_|this.core.clone()) {
                core.closed().await;
                tracing::warn!("lost the core; reconnecting");
                let mut failures=0;
                let notice=crate::platform::wsl::active().map(|_|mods::new_overlay_id());
                let fresh=loop {
                    let (delay,message)=reconnect_wait(crate::platform::wsl::active(),failures);
                    if failures==3 && let (Some(message),Some(id))=(message,notice.as_ref()) && this.update_in(cx,|this,window,cx|{
                        let spec=json!({
                            "kind":"toast",
                            "notification":{
                                "title":message,
                                "body":"Herdr will reconnect automatically. Your last layout is kept.",
                                "level":"warning"
                            }
                        });
                        this.open_overlay(id.clone(),spec,window,cx);
                    }).is_err() {return;}
                    cx.background_executor().timer(delay).await;
                    if let Ok(core)=cx.background_executor().spawn(async{Core::connect()}).await {
                        break core;
                    }
                    failures=failures.saturating_add(1);
                };
                if this.update_in(cx,|this,window,cx| {
                    if let Some(id)=&notice {this.close_overlay(id,window,cx);}
                    this.reconnected(fresh,cx);
                }).is_err() {break;}
            }
        }));
    }

    pub(in crate::window) fn reconnected(&mut self, core: Arc<Core>, cx: &mut Context<Self>) {
        tracing::info!("reconnected to the core");
        self.core_generation += 1;
        self.terminal_changes.closing.clear();
        self.history.reset();
        self.closed.reset();
        self.documents_watching = false;
        for (machine, slot) in &mut self.documents {
            slot.available = false;
            slot.connected = machine.is_empty();
            slot.read_attempted = false;
            slot.pending = None;
            slot.blocked = false;
        }
        self.core = core.clone();
        self.publish_snapshot(cx);
        for t in self.terms.values() {
            t.view.update(cx, |v, cx| v.reattach(core.clone(), cx));
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::reconnect_wait;
    #[test]
    fn wsl_reconnect_wait_shows_status_after_three_failures_and_caps_backoff() {
        use std::time::Duration;
        assert_eq!(
            reconnect_wait(Some("Ubuntu"), 0),
            (Duration::from_secs(1), None)
        );
        assert_eq!(
            reconnect_wait(Some("Ubuntu"), 2),
            (Duration::from_secs(3), None)
        );
        assert_eq!(
            reconnect_wait(Some("Ubuntu"), 3),
            (
                Duration::from_secs(4),
                Some("Waiting for WSL (Ubuntu)…".into())
            )
        );
        assert_eq!(
            reconnect_wait(Some("Ubuntu"), u32::MAX).0,
            Duration::from_secs(5)
        );
        assert_eq!(reconnect_wait(None, 100), (Duration::from_secs(1), None));
    }
}
