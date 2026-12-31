//! Desktop supplies the implementation of the "herdr" module at mount time.
//! Only a mounted view receives a command inbox. Checks and link handlers share the module surface.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod browser;
mod commands;
mod control;
mod desktop;
mod input;
mod notifications;
mod pickers;
mod previews;
mod system;

use super::{
    Instance, Request,
    snapshots::{Reads, Snapshots},
};
use crate::workspace::{DECLARATIONS, app_dir, home, os_home};
pub use commands::CopyHandle;
#[cfg(test)]
pub(super) use desktop::disabled_updates;
pub use desktop::note_fonts;
use herdr_shell::{Capabilities, ExecuteGrant, HostModule, HostValue, NetworkGrant, Policy};
use serde_json::Value;
use std::{cell::RefCell, rc::Rc};

pub struct WindowHost {
    sender: async_channel::Sender<Request>,
    pub snapshots: Rc<Snapshots>,
    pub shortcuts: crate::keys::Shortcuts,
    pub keyboard: Rc<crate::keys::KeyboardMode>,
    input: input::Dispatch,
    agent_order: RefCell<Vec<String>>,
}

enum Binding<'a> {
    Check,
    Link(&'a Instance),
    View(&'a Instance, commands::Inbox),
}

pub(super) fn check_policy() -> Policy {
    // No live window receives effects from a headless check.
    WindowHost::channel(Default::default())
        .0
        .bind(Binding::Check)
}

impl WindowHost {
    pub(super) fn channel(
        shortcuts: crate::keys::Shortcuts,
    ) -> (Rc<Self>, async_channel::Receiver<Request>) {
        let (sender, receiver) = async_channel::unbounded();
        (
            Rc::new(Self {
                sender,
                snapshots: Rc::default(),
                shortcuts,
                keyboard: Rc::default(),
                input: input::Dispatch::default(),
                agent_order: RefCell::default(),
            }),
            receiver,
        )
    }

    pub fn sender(&self) -> async_channel::Sender<Request> {
        self.sender.clone()
    }

    pub fn post(&self, effect: Request) {
        let _ = self.sender.try_send(effect);
    }

    fn bind(self: &Rc<Self>, binding: Binding<'_>) -> Policy {
        let (inst, inbox) = match binding {
            Binding::Check => (None, None),
            Binding::Link(inst) => (Some(inst), None),
            Binding::View(inst, inbox) => (Some(inst), Some(inbox)),
        };
        let name = inst.map(|i| i.name.clone()).unwrap_or_default();
        let props = inst.map(|i| i.props.clone()).unwrap_or_default();
        let route = inbox.as_ref().map(|inbox| inbox.id);
        let reads = inbox
            .as_ref()
            .map_or_else(|| Reads::new(&self.snapshots), |inbox| inbox.reads.clone());
        let module = HostModule::new("herdr");
        let module = reads
            .bind(module, &props)
            .function("props", move |_| Ok(super::to_host(&props)));
        let module = system::bind(module, inst.is_none());
        let module = desktop::bind(module, self.clone());
        let module = pickers::bind(module);
        let module = input::bind(module, route, self.clone());
        let module = commands::bind(module, inbox);
        let module = notifications::bind(module, name, self.clone()).declarations(DECLARATIONS);
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        let module = match route {
            Some(copy) if inst.is_some_and(|inst| inst.name == "nix-browser") => {
                browser::bind(module, self.clone(), copy)
            }
            _ => module,
        };
        let policy = Policy::new();
        #[cfg(target_os = "linux")]
        let policy = if inst.is_some() {
            let links = self.clone();
            policy.with_url_opener(move |url| links.route_browser_url(url))
        } else {
            policy
        };
        policy
            .with_host_module(module)
            .expect("herdr module is valid")
    }

    pub(super) fn bind_copy(self: &Rc<Self>, inst: &Instance) -> (CopyHandle, Policy) {
        let (handle, inbox) = commands::channel(Reads::new(&self.snapshots));
        (handle, self.bind(Binding::View(inst, inbox)))
    }

    pub fn policy_for_copy(self: &Rc<Self>, inst: &Instance) -> (CopyHandle, Policy) {
        let (handle, policy) = self.bind_copy(inst);
        (handle, grant(inst, policy))
    }

    pub(super) fn link_policy(self: &Rc<Self>, name: &str) -> Policy {
        let inst = Instance {
            name: name.to_owned(),
            props: Value::Null,
        };
        grant(&inst, self.bind(Binding::Link(&inst)))
    }
}

pub(super) fn capabilities() -> Capabilities {
    let mut read_roots = vec![home()];
    if crate::platform::wsl::active().is_some() {
        read_roots.push(os_home());
    }
    Capabilities::new()
        .read_roots(read_roots)
        .write_roots([app_dir()])
        .execute(ExecuteGrant::Unrestricted)
        .network(NetworkGrant::Unrestricted)
        .storage(true)
        .clipboard_read(true)
        .clipboard_write(true)
}

// Only storage is shared by instance identity. Commands and subscriptions belong to a mount.
fn grant(inst: &Instance, policy: Policy) -> Policy {
    let path = crate::workspace::mod_store_path(&app_dir(), &inst.name, &inst.props);
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    policy
        .with_application(inst.key())
        .with_capabilities(capabilities())
        .with_shared_storage_path(path)
}

fn strings(v: Option<&HostValue>) -> Vec<String> {
    v.and_then(HostValue::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn opt_str(v: Option<&HostValue>, key: &str) -> Option<String> {
    v.and_then(|o| o.get(key))
        .and_then(HostValue::as_str)
        .map(str::to_owned)
}

/// Start blocking work at invocation. A closing mod can be released before its
/// script gets another turn to poll the promise.
fn worker(
    lost: &'static str,
    task: impl FnOnce() -> Result<HostValue, String> + Send + 'static,
) -> impl std::future::Future<Output = herdr_shell::HostResult> + Send {
    let (tx, rx) = async_channel::bounded(1);
    let run = move || {
        let _ = tx.send_blocking(task());
    };
    #[cfg(not(test))]
    std::thread::spawn(run);
    // GPUI's deterministic test executor cannot be woken from another thread.
    #[cfg(test)]
    run();
    async move {
        rx.recv()
            .await
            .map_err(|_| herdr_shell::HostError::new(lost))?
            .map_err(herdr_shell::HostError::new)
    }
}
