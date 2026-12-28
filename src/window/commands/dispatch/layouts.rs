use super::Update;
use crate::layout::{Node, Size as Span};
use crate::layout_sync;
use crate::window::configuration::layouts::{layout_path, state_path};
use crate::window::{AppWindow, write_atomic};
use gpui::*;
use serde_json::Value;

impl AppWindow {
    pub(super) fn layout_command(
        &mut self,
        name: &str,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Update, String> {
        match name {
            "layout.set" if self.layout_name == crate::workspace::MAIN => {
                let n = match serde_json::from_value::<Node>(
                    args.get("layout").cloned().unwrap_or_default(),
                ) {
                    Ok(n) => n,
                    Err(e) => return Err(format!("layout: {e}")),
                };
                if layout_sync::without_clicks(&self.chrome, &n) != self.chrome {
                    return Err("Only click state can be changed on the main layout".into());
                }
                let state = layout_sync::State::between(&self.file_chrome, &n);
                self.reset_divider_interaction();
                *self.chrome_mut() = self.file_chrome.clone();
                state.apply(self.chrome_mut());
                self.apply_look(window, cx);
            }
            // A deliberate edit: the file becomes this tree, clicks start over.
            "layout.set" => {
                match serde_json::from_value::<Node>(
                    args.get("layout").cloned().unwrap_or_default(),
                ) {
                    Ok(mut n) => {
                        n.fill_ids(&mut || crate::model::fresh_id("n", None));
                        let text = layout_sync::text_of(&n);
                        if !write_atomic(&layout_path(&self.layout_name), &text) {
                            return Err(format!("cannot write layouts/{}.json", self.layout_name));
                        }
                        if text != self.written_layout {
                            self.links.failed_enrollments.clear();
                        }
                        self.written_layout = text;
                        self.layout_file_ok = true;
                        self.reset_divider_interaction();
                        self.report_skipped_layout_options(&n);
                        self.file_chrome = n.clone();
                        *self.chrome_mut() = n;
                        self.write_state(&layout_sync::State::default());
                        self.apply_look(window, cx);
                    }
                    Err(e) => return Err(format!("layout: {e}")),
                }
            }
            "layout.toggle" | "layout.show" | "layout.hide" => {
                let id = Self::text_arg(args, "id").unwrap_or_default();
                if let Some(mod_name) = self
                    .option_projection
                    .as_ref()
                    .and_then(|p| p.missing_mod(id))
                {
                    return Err(format!("{id:?} needs the mod {mod_name}"));
                }
                if self.option_binds(id, "hidden") {
                    return Err(format!(
                        "{id:?} visibility is controlled by a layout option in settings.json"
                    ));
                }
                let Some(n) = self.chrome_mut().find_mut(id) else {
                    return Err(format!("no node {id:?} in the shown layout"));
                };
                n.hidden = match name {
                    "layout.toggle" => !n.hidden,
                    "layout.show" => false,
                    _ => true,
                };
            }
            "layout.resize-panel" => {
                let id = Self::text_arg(args, "id").unwrap_or_default();
                let direction = Self::text_arg(args, "direction").unwrap_or_default();
                let amount = args.get("px").and_then(Value::as_f64).unwrap_or(24.) as f32;
                self.move_panel_divider(id, direction, amount);
            }
            "layout.resize" => {
                let id = Self::text_arg(args, "id").unwrap_or_default();
                if self.option_binds(id, "size") {
                    return Err(format!(
                        "{id:?} size is controlled by a layout option in settings.json"
                    ));
                }
                let Some(n) = self.find_node_mut(id) else {
                    return Err(format!("no node {id:?}"));
                };
                if let Some(px) = args.get("px").and_then(Value::as_f64) {
                    n.size = Some(Span::Px { px: px as f32 });
                } else if let Some(w) = args.get("weight").and_then(Value::as_f64) {
                    n.size = Some(Span::Weight { weight: w as f32 });
                }
            }
            "layout.reset" => {
                let name =
                    Self::string_arg(args, "name").unwrap_or_else(|| self.layout_name.clone());
                if name != crate::workspace::MAIN {
                    return Err(format!("{name:?} isn't a layout Herdr ships"));
                }
                if let Err(e) = herdr_storage::move_aside(&layout_path(&name), "old")
                    && e.kind() != std::io::ErrorKind::NotFound
                {
                    return Err(format!("cannot set layouts/{name}.json aside: {e}"));
                }
                if !write_atomic(&layout_path(&name), crate::workspace::MAIN_JSON) {
                    return Err(format!("cannot write layouts/{name}.json"));
                }
                let _ = std::fs::remove_file(state_path(&name));
                if name == self.layout_name {
                    self.load_layout(&name);
                    self.apply_look(window, cx);
                }
            }
            "layout.select" => {
                let (s, ch) = (
                    Self::text_arg(args, "stack").unwrap_or_default(),
                    Self::text_arg(args, "child").unwrap_or_default(),
                );
                if !self.chrome_mut().select(s, ch) {
                    return Err(format!("no stack {s:?} with a child {ch:?}"));
                }
            }
            _ => return Err(format!("unhandled command {name:?}")),
        }
        Ok(Update::Sync)
    }
}
