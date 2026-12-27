//! Desktop supplies the implementation of the "herdr" module at mount time.
//! Each binding group receives only the per-copy context it uses.
mod desktop;
mod input;
mod notifications;
mod pickers;
mod previews;
mod routes;
mod system;

#[cfg(test)]
pub(super) use desktop::disabled_updates;
pub use desktop::{agent_order, note_fonts};
pub use input::{Whistle, final_cleanup};
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub use routes::browser_closed;
pub use routes::{send_command, send_command_to, set_shown_copies};

use super::{Instance, snapshots};
use crate::workspace::{DECLARATIONS, app_dir, home, os_home};
use herdr_shell::{Capabilities, ExecuteGrant, HostModule, HostValue, NetworkGrant, Policy};
use serde_json::Value;
use std::{cell::Cell, rc::Rc};

pub(super) enum ModHost {
    Check,
    Copy(Instance, u64, Rc<Whistle>),
}

impl ModHost {
    pub(super) fn policy(self) -> Policy {
        let (name, props, route, whistle) = match self {
            Self::Check => (String::new(), Value::Null, None, Rc::default()),
            Self::Copy(inst, id, whistle) => (inst.name, inst.props, Some(id), whistle),
        };
        let module = HostModule::new("herdr");
        let module = snapshots::bind(module, route, &props)
            .function("props", move |_| Ok(super::to_host(&props)));
        let module = system::bind(module, route.is_none());
        let module = desktop::bind(module);
        let module = pickers::bind(module);
        let module = input::bind(module, route, whistle);
        let module = routes::bind(module, route, &name);
        let module = notifications::bind(module, name);
        Policy::new()
            .with_host_module(module.declarations(DECLARATIONS))
            .expect("herdr module is valid")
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

/// Each copy owns a command destination and a host module. Copies of the
/// same block share persistent storage by path.
pub fn policy_for_copy(inst: &Instance, whistle: Rc<Whistle>) -> (u64, Policy) {
    thread_local! {
        static COPY_SEQ: Cell<u64> = const { Cell::new(0) };
    }
    let copy = COPY_SEQ.with(|s| {
        s.set(s.get() + 1);
        s.get()
    });
    let path = crate::workspace::mod_store_path(&app_dir(), &inst.name, &inst.props);
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    let policy = ModHost::Copy(inst.clone(), copy, whistle)
        .policy()
        .with_application(inst.key())
        .with_capabilities(capabilities())
        .with_shared_storage_path(path);
    (copy, policy)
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
