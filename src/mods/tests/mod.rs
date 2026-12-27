use super::*;
use crate::mods::host::{capabilities, disabled_updates};
use gpui::{Empty, IntoElement, Render, TestAppContext};
use herdr_shell::{Capabilities, HostError, HostModule, Policy, ShellRoot, ShellRuntime};
use std::{cell::RefCell, path::PathBuf};

mod lifecycle;
mod render;

fn script_fixture(source: &str) -> tempfile::TempDir {
    let dir = crate::test_home();
    std::fs::write(dir.path().join("main.js"), source).unwrap();
    dir
}

fn script_window(
    cx: &mut TestAppContext,
    path: &Path,
    policy: Policy,
) -> gpui::WindowHandle<Mounted> {
    let runtime = ShellRuntime::new_isolated().unwrap();
    cx.add_window(|window, cx| Mounted(runtime.try_load(path, policy, window, cx).unwrap()))
}

struct Mounted(gpui::Entity<ShellRoot>);
impl Render for Mounted {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}
