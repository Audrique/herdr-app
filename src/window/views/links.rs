use crate::layout::Node;
use crate::mods;
use crate::window::configuration::layouts::layout_path;
use crate::window::{AppWindow, QUITTING, SWAP, workspace_file, write_atomic};
use gpui::*;
use serde_json::json;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

#[derive(Default)]
pub(in crate::window) struct LinkHandlers {
    pub(in crate::window) active: Rc<RefCell<crate::terminal::links::Handlers>>,
    pub(in crate::window) failed_enrollments: HashSet<String>,
    pub(in crate::window) errors: BTreeMap<String, String>,
    pub(in crate::window) tasks: HashMap<String, Task<()>>,
}

impl AppWindow {
    pub(in crate::window) fn unseen_link_handlers(&self) -> impl Iterator<Item = &String> {
        let eligible = self.runtime.is_some()
            && self.layout_file_ok
            && self.layout_name != crate::workspace::MAIN;
        self.folders
            .iter()
            .filter(move |(id, found)| {
                eligible
                    && !found.link_rules.is_empty()
                    && !self.links.failed_enrollments.contains(*id)
                    && !self.seen.contains(&format!("links:{id}"))
            })
            .map(|(id, _)| id)
    }

    pub(in crate::window) fn enroll_link_handlers(&mut self) {
        let pending: Vec<_> = self.unseen_link_handlers().cloned().collect();
        if pending.is_empty() || QUITTING.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let added: Vec<_> = pending
            .iter()
            .filter(|id| !self.chrome.link_handlers.contains(id))
            .cloned()
            .collect();
        if !added.is_empty() {
            self.chrome_mut()
                .link_handlers
                .extend(added.iter().cloned());
            self.save_layout();
        }

        // A write can fail or lose to an external edit. Remove any unsaved
        // additions and retry those IDs when the layout changes or reopens.
        let persisted = std::fs::read_to_string(layout_path(&self.layout_name))
            .ok()
            .and_then(|text| serde_json::from_str::<Node>(&text).ok())
            .map(|layout| layout.link_handlers)
            .unwrap_or_default();
        self.chrome
            .link_handlers
            .retain(|id| !added.contains(id) || persisted.contains(id));
        let seen_before = self.seen.len();
        for id in pending {
            if persisted.contains(&id) {
                self.seen.insert(format!("links:{id}"));
            } else {
                self.links.failed_enrollments.insert(id);
            }
        }
        if self.seen.len() != seen_before {
            write_atomic(
                &workspace_file("seen.json"),
                &serde_json::to_string(&self.seen).unwrap_or_default(),
            );
        }
    }

    pub(in crate::window) fn refresh_link_handlers(&self) {
        *self.links.active.borrow_mut() = self
            .chrome
            .link_handlers
            .iter()
            .filter_map(|id| {
                let rules = &self.folders.get(id)?.link_rules;
                (!rules.is_empty()).then(|| (id.clone(), rules.clone()))
            })
            .collect();
    }

    fn open_default_link(&self, target: &crate::terminal::links::Target) {
        #[cfg(target_os = "linux")]
        if let crate::terminal::links::Target::Url(url) = target
            && self.host.route_browser_url(url)
        {
            return;
        }
        crate::terminal::links::open(target);
    }

    pub(in crate::window) fn handle_link(
        &mut self,
        block: &str,
        address: &str,
        click: &crate::terminal::links::Click,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if click.handlers.is_empty() {
            if let Some(target) = &click.native {
                self.open_default_link(target);
            }
            return;
        }
        let pane = block.strip_suffix(SWAP).unwrap_or(block);
        let tab = self.model.tab_of(pane);
        let space = self
            .model
            .space_of(pane)
            .or_else(|| self.model.active_space());
        let source = json!({
            "terminal": address,
            "machine": address.split_once('/').map(|(machine, _)| machine),
            "cwd": self.directories.cwds.get(address),
            "pane": tab.map(|_| pane),
            "tab": tab.or_else(|| self.model.active_tab()).map(|t| &t.id),
            "space": space.map(|s| &s.id),
        });
        let handlers: Vec<_> = click
            .handlers
            .iter()
            .map(|(id, link)| {
                (
                    id.clone(),
                    (self.folders.get(id).map(|f| f.dir.clone()), link.clone()),
                )
            })
            .collect();
        let native = click.native.clone();
        let id = mods::new_overlay_id();
        let task_id = id.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = crate::terminal::links::dispatch(handlers, |name, (dir, link)| {
                let call = this.update_in(cx, |this, window, cx| {
                    this.links.errors.remove(name);
                    let dir = dir.ok_or_else(|| anyhow::anyhow!("no mod folder {name:?}"))?;
                    let payload = json!({ "link": link, "source": source });
                    Ok::<_, anyhow::Error>(mods::handle_link(
                        &this.host, name, &dir, &payload, window, cx,
                    ))
                });
                async move {
                    let call = call
                        .map_err(|e| e.to_string())?
                        .map_err(|e| format!("{e:#}"))?;
                    call.await.map_err(|e| format!("{e:#}"))
                }
            })
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(task) = this.links.tasks.remove(&task_id) {
                    task.detach();
                }
                match result {
                    Ok(false) => {
                        if let Some(target) = native {
                            this.open_default_link(&target);
                        }
                    }
                    Ok(true) => {}
                    Err((name, error)) => {
                        tracing::warn!(mod_name = %name, "link.js: {error}");
                        this.error_notice(
                            &format!("Link handler {name} failed"),
                            &error,
                            window,
                            cx,
                        );
                        this.links.errors.insert(name, error);
                    }
                }
            });
        });
        self.links.tasks.insert(id, task);
    }
}
