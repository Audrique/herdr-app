use super::*;
use gpui::{IntoElement, Render, TestAppContext};
use herdr_shell::{ShellRoot, ShellRuntime, policy::Policy};

mod host;
mod lifecycle;
mod render;

struct Empty;
impl Render for Empty {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        gpui::div()
    }
}

struct Mounted(gpui::Entity<ShellRoot>);
impl Render for Mounted {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}
