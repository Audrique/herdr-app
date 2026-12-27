pub(in crate::window) mod layouts;
pub(in crate::window) mod watch;

use crate::layout::{Content, Node};
use crate::mods;
use crate::window::configuration::layouts::{install_layouts, state_path};
use crate::window::{AppWindow, modified_at, workspace_file};
use crate::workspace::settings;
use gpui::*;

impl AppWindow {
    fn report_config_error(&self, what: &str, message: &str) {
        tracing::warn!("{what}.json not applied: {message}");
        let _ = std::fs::write(
            workspace_file(&format!("{what}.error")),
            format!("{what}.json was not applied: {message}\n"),
        );
    }

    pub(in crate::window) fn shown_chrome(&self) -> &Node {
        self.option_projection
            .as_ref()
            .map_or(&self.chrome, |projection| &projection.tree)
    }

    pub(in crate::window) fn chrome_mut(&mut self) -> &mut Node {
        self.option_projection_dirty = true;
        &mut self.chrome
    }

    pub(in crate::window) fn refresh_option_projection(&mut self) -> bool {
        if !std::mem::take(&mut self.option_projection_dirty) {
            return false;
        }
        let next = self.chrome.project_options(
            &self.file_chrome,
            &self
                .chrome
                .resolve_options(&self.person.layouts[&self.layout_name]),
            |name| self.folders.get(name).is_some_and(|folder| folder.has_view),
        );
        let previous = self.option_projection.as_ref();
        let next_tree = next.as_ref();
        let effects_changed = crate::layout::Projection::effects_changed(previous, next_tree);
        let changed = effects_changed || next_tree.map(|p| &p.tree) != previous.map(|p| &p.tree);
        if effects_changed {
            // A terminal launched during sync must wait for the next measured context.
            let mut bounds = self.bounds.borrow_mut();
            for tree in [
                self.shown_chrome(),
                next.as_ref().map_or(&self.chrome, |p| &p.tree),
            ] {
                for node in tree
                    .walk()
                    .into_iter()
                    .filter(|node| matches!(node.content(), Some(Content::Tab { .. })))
                {
                    bounds.remove(&node.id);
                }
            }
            self.hidden_fit = Default::default();
        }
        self.option_projection = next;
        changed
    }

    pub(in crate::window) fn option_binds(&self, id: &str, field: &str) -> bool {
        self.option_projection
            .as_ref()
            .is_some_and(|projection| projection.binds(id, field))
    }

    /// Runs with the shown layout's look (its root node) at the person's zoom.
    pub(in crate::window) fn apply_look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_option_projection();
        // A layout's fonts arrive with its mod: added since the start, they load now.
        if settings::load_home_fonts(cx) {
            mods::note_fonts(cx);
        }
        let s = settings::Settings::compose(&self.person, &self.shown_chrome().look);
        let problems = s.problems();
        if !problems.is_empty() {
            self.report_layout(&problems.join("; "));
        }
        if settings::set(s) {
            for term in self.terms.values() {
                term.view.read(cx).refresh_theme();
            }
            self.sync_terminal_padding(cx);
            mods::apply_theme(cx);
            self.refresh_mods(cx);
            window.refresh();
        }
    }

    pub(in crate::window) fn read_config(&mut self, cx: &mut Context<Self>) -> (bool, bool) {
        let s_time = modified_at(&settings::path());
        let settings_changed = s_time.is_none() || s_time != self.watched.settings;
        if settings_changed {
            let loaded = settings::load_person();
            match loaded {
                Ok(p) => {
                    self.option_projection_dirty = true;
                    self.person = p;
                    let _ = std::fs::remove_file(workspace_file("settings.error"));
                }
                Err(e) => self.report_config_error("settings", &e),
            }
            self.watched.settings = s_time;
        }
        let k_time = modified_at(&crate::keys::path());
        let client = crate::keys::source::read();
        if k_time.is_none() || k_time != self.watched.keys || client != self.watched.client_keys {
            let mut document = crate::keys::source::prepare(client.as_ref());
            let loaded = crate::keys::load(cx, document.as_mut());
            crate::keys::source::publish(document.as_ref());
            match loaded {
                Ok(bindings) => {
                    crate::keys::install(bindings, cx);
                    #[cfg(target_os = "linux")]
                    if let Some(session) = &self.browser {
                        session.sync_keys(cx);
                    }
                    let _ = std::fs::remove_file(workspace_file("keys.error"));
                }
                Err(e) => {
                    self.report_config_error("keys", &e);
                    if self.watched.keys.is_none() {
                        // A bad client file on first launch must not disable
                        // existing terminal shortcuts or entry into Whistle.
                        let fallback = crate::keys::load(cx, None).unwrap_or_default();
                        crate::keys::install(fallback, cx);
                    }
                }
            }
            self.watched.keys = modified_at(&crate::keys::path());
            self.watched.client_keys = client;
        }
        let p_time = modified_at(&crate::workspace::programs::path());
        let programs_changed = p_time != self.watched.programs;
        if programs_changed {
            match crate::workspace::programs::load() {
                Ok(()) => {
                    let _ = std::fs::remove_file(workspace_file("programs.error"));
                }
                Err(e) => self.report_config_error("programs", &e),
            }
            self.watched.programs = p_time;
        }
        (settings_changed, programs_changed)
    }

    pub(in crate::window) fn reload_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (settings_changed, programs_changed) = self.read_config(cx);
        if settings_changed {
            let changed = self.refresh_option_projection();
            self.apply_look(window, cx);
            if changed {
                self.reset_divider_interaction();
                self.sync_views(window, cx);
            } else if self.publish_layout_options() {
                self.refresh_snapshot_mods(cx);
            }
        }
        if programs_changed {
            self.publish_snapshot(cx);
        }
    }

    /// An explicit app.reset preserves a backup of the workspace and key file.
    pub(in crate::window) fn reset_configuration(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let layout = format!("layouts/{}.json", self.layout_name);
        for name in [layout.as_str(), "keys.json"] {
            match herdr_storage::move_aside(&workspace_file(name), "reset") {
                Ok(backup) => tracing::warn!("app.reset saved {name} in {}", backup.display()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("cannot set {name} aside: {error}")),
            }
        }
        let _ = std::fs::remove_file(state_path(&self.layout_name));
        self.watched.keys = None;
        install_layouts(&self.host);
        self.drop_layout_copies(window, cx);
        self.load_layout("main");
        self.apply_look(window, cx);
        self.focused_pane = None;
        self.agent_focused = None;
        let ids: Vec<String> = self.overlays.iter().map(|o| o.id.clone()).collect();
        for id in ids {
            self.close_overlay(&id, window, cx);
        }
        self.reload_config(window, cx);
        Ok(())
    }
}
