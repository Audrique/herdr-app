use crate::mods::Request;
use crate::window::session::terminals::children_by_parent;
use crate::window::{AppWindow, home, workspace_file};
use crate::workspace::settings;
use gpui::*;
use serde_json::{Value, json};
use std::io::Write as _;

impl AppWindow {
    pub(in crate::window) fn receive_requests(
        &mut self,
        requests: async_channel::Receiver<Request>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._tasks.push(cx.spawn_in(window, async move |this, cx| {
            while let Ok(req) = requests.recv().await {
                let req = match req {
                    Request::Control { cmd, reply } => {
                        if let Some(path) = cmd.get("shot").and_then(Value::as_str) {
                            if this.upgrade().is_none() {
                                break;
                            }
                            (**cx).update(crate::terminal::flush_output_clock);
                            let body = match save_shot(
                                cx.window_handle(),
                                cx,
                                std::path::Path::new(path),
                            ) {
                                Ok(()) => json!({ "path": path }),
                                Err(error) => {
                                    json!({ "error": format!("cannot save screenshot: {error:#}") })
                                }
                            };
                            let _ = reply.channel.send(body);
                            continue;
                        }
                        Request::Control { cmd, reply }
                    }
                    other => other,
                };
                if this
                    .update_in(cx, |this, window, cx| this.handle_request(req, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    pub(in crate::window) fn handle_request(
        &mut self,
        req: Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match req {
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            Request::EditBrowser(copy) => self.edit_browser(copy, window, cx),
            #[cfg(target_os = "linux")]
            Request::LaunchBrowser { copy, choice, url } => {
                self.launch_browser(copy, choice, url, window, cx)
            }
            Request::Run { name, args } => self.run(&name, args, window, cx),
            Request::OpenOverlay { id, spec } => self.open_overlay(id, spec, window, cx),
            Request::CloseOverlay { id } => self.close_overlay(&id, window, cx),
            Request::SetWindowTitle(title) => {
                window.set_window_title(title.as_deref().unwrap_or("Herdr"))
            }
            Request::SetBadge(text) => crate::platform::badge::set(text.as_deref()),
            Request::SystemNotify(notification) => cx.show_system_notification(notification),
            Request::WithdrawSystemNotification(tag) => {
                cx.dismiss_system_notification(&tag).detach()
            }
            Request::WhistleFullscreen {
                anchor,
                generation,
                target,
            } => {
                self.sync_fullscreen(anchor, generation, target, window, cx);
            }
            Request::Changed => self.refresh_snapshot_mods(cx),
            Request::Control { cmd, reply } => {
                let mut reply = Some(reply);
                let value = if let Some(name) = cmd.get("do").and_then(Value::as_str) {
                    let args = cmd.get("args").cloned().unwrap_or(Value::Null);
                    self.run_command(name, args, false, &mut reply, window, cx)
                } else {
                    self.control(cmd, window, cx)
                };
                if let Some(reply) = reply {
                    let _ = reply.channel.send(value);
                }
            }
        }
    }

    pub(in crate::window) fn control(
        &mut self,
        cmd: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Value {
        if cmd.get("commands").is_some() {
            return crate::commands::listing();
        }
        // Herdr was launched again: this window comes to the front instead.
        if cmd.get("raise").is_some() {
            cx.activate(true);
            window.activate_window();
            return json!({ "ok": true });
        }
        if cmd.get("ls").is_some() {
            return self.list_spaces();
        }
        if cmd.get("status").is_some() {
            let round = |v: f32| (v as f64 * 100.0).round() / 100.0;
            let errors: Vec<String> = ["settings", "keys", "layout", "programs"]
                .iter()
                .filter_map(|w| std::fs::read_to_string(workspace_file(&format!("{w}.error"))).ok())
                .chain(
                    self.copies
                        .values()
                        .filter_map(|c| Some(format!("mod {}: {}", c.inst.name, c.error()?))),
                )
                .chain(self.folders.iter().filter_map(|(id, f)| {
                    Some(format!("mod {id}: {}", f.manifest_error.as_ref()?))
                }))
                .chain(
                    self.links
                        .errors
                        .iter()
                        .map(|(id, err)| format!("mod {id}: link.js: {err}")),
                )
                .chain(self.documents.iter().filter_map(|(m, s)| {
                    s.error
                        .as_ref()
                        .map(|e| format!("layout {}: {e}", if m.is_empty() { "local" } else { m }))
                }))
                .collect();
            return json!({
                "zoom": round(settings::zoom()),
                "font_size": round(settings::font_size()),
                "ui_font_size": round(settings::ui_font_size()),
                "space": self.model.active,
                "tab": self.model.active_tab().map(|c| c.id.clone()),
                "focused_pane": self.focused_pane,
                "layout": self.layout_name,
                "agent": self.shown_agent(),
                "floats": self.float_status(),
                "overlays": self.overlays.iter().map(|o| match &o.layout {
                    Some(_) => Some("layout".to_owned()),
                    None => self.copies.get(&o.slot).map(|c| c.inst.name.clone()),
                }).collect::<Vec<_>>(),
                "errors": errors,
            });
        }
        json!({ "error": "expected { do }, { ls }, { commands } or { status }" })
    }

    /// Spaces, their tabs and terminals, for `herdr-app ls`. Sub-agents are listed
    /// under the terminal that started them.
    fn list_spaces(&self) -> Value {
        let m = &self.model;
        let children = children_by_parent(&self.inventory.live);
        let terminal = |pane: &str, addr: &str| {
            let agent = m.agent(addr);
            json!({
                "terminal": addr, "pane": pane, "status": agent.and_then(|a| a.status()),
                "app": agent.and_then(|a| a.app.as_deref()),
                "name": self.inventory.live.get(addr).and_then(|r| r.get("name")),
                "sub_agents": children.get(addr).map(Vec::as_slice).unwrap_or_default(),
            })
        };
        let home = home();
        let active = m.active_index();
        let mut spaces = Vec::with_capacity(m.spaces.len());
        for (i, space) in m.spaces.iter().enumerate() {
            let selected = space.active_tab().map(|t| &t.id);
            let mut tabs = Vec::with_capacity(space.tabs.len());
            for (index, tab) in space.tabs.iter().enumerate() {
                let terms: Vec<_> = tab
                    .root
                    .terminals()
                    .into_iter()
                    .filter_map(|n| Some(terminal(&n.id, n.terminal()?)))
                    .collect();
                tabs.push(json!({
                    "id": tab.id, "name": tab.display_name(index), "active": Some(&tab.id) == selected,
                    "settled": tab.settled.is_some(), "terminals": terms
                }));
            }
            spaces.push(json!({
                "id": space.id, "name": m.space_name(space, &home),
                "folder": space.folder, "machine": space.machine, "active": active == Some(i), "tabs": tabs
            }));
        }
        json!({ "spaces": spaces, "recent": m.recent })
    }
}

/// Encode in memory so GPU errors leave an existing image untouched.
fn save_shot<C: gpui::AppContext>(
    window: gpui::AnyWindowHandle,
    cx: &mut C,
    path: &std::path::Path,
) -> anyhow::Result<()> {
    let image = window.render_current_to_image(cx)?;
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, image.width(), image.height());
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        encoder.write_header()?.write_image_data(image.as_raw())?;
    }
    herdr_storage::replace_file(path, |file| {
        file.write_all(&bytes)?;
        file.sync_all()
    })?;
    Ok(())
}
