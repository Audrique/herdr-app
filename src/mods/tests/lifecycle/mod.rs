use super::*;
use gpui::VisualTestContext;
use std::ops::Deref;
use std::{
    cell::Cell,
    rc::Rc,
    sync::{Arc, atomic::Ordering},
    time::Instant,
};

mod close;
mod commands;
mod drag;
mod network;
mod scroll;

fn copy_policy(name: &str) -> (CopyHandle, Policy) {
    WindowHost::channel(Default::default())
        .0
        .bind_copy(&Instance {
            name: name.into(),
            props: Value::Null,
        })
}

fn record_notes(policy: Policy) -> (Policy, Rc<RefCell<Vec<String>>>) {
    collect_notes(policy, |a| Ok(a.string(0)?.to_owned()))
}

fn collect_notes<T: 'static>(
    policy: Policy,
    parse: impl Fn(&herdr_shell::HostArguments) -> Result<T, HostError> + 'static,
) -> (Policy, Rc<RefCell<Vec<T>>>) {
    let notes = Rc::new(RefCell::new(Vec::new()));
    let calls = notes.clone();
    let policy = policy
        .with_host_module(HostModule::new("fixture").function("note", move |a| {
            calls.borrow_mut().push(parse(a)?);
            Ok(HostValue::Null)
        }))
        .unwrap();
    (policy, notes)
}

fn load_fixture(
    cx: &mut TestAppContext,
    path: &Path,
    policy: Policy,
) -> (
    Rc<ShellRuntime>,
    gpui::WindowHandle<Empty>,
    gpui::Entity<ShellRoot>,
) {
    let runtime = ShellRuntime::new().unwrap();
    let window = cx.add_window(|_, _| Empty);
    let root = window
        .update(cx, |_, window, cx| {
            runtime.try_load(path, policy, window, cx).unwrap()
        })
        .unwrap();
    (runtime, window, root)
}
