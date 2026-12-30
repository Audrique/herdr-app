use super::Reads;
use super::control::{self, Control};
use herdr_shell::{HostError, HostModule, HostValue};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone)]
pub struct CopyHandle {
    pub id: u64,
    commands: async_channel::Sender<String>,
    control: Control,
    reads: Rc<Reads>,
}

impl PartialEq for CopyHandle {
    fn eq(&self, other: &Self) -> bool {
        self.commands.same_channel(&other.commands)
    }
}

impl CopyHandle {
    pub(crate) fn request(
        &self,
        name: &str,
        args: serde_json::Value,
        reply: std::sync::mpsc::Sender<serde_json::Value>,
    ) {
        self.control.submit(name, args, reply);
    }

    pub fn send(&self, command: &str) -> bool {
        self.commands.try_send(command.to_owned()).is_ok()
    }

    pub fn snapshot_changed(&self) -> bool {
        self.reads.changed()
    }
}

pub(super) struct Inbox {
    pub id: u64,
    commands: async_channel::Receiver<String>,
    control: Control,
    pub reads: Rc<Reads>,
}

pub(super) fn channel(reads: Rc<Reads>) -> (CopyHandle, Inbox) {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let (sender, receiver) = async_channel::unbounded();
    let control = Control::default();
    (
        CopyHandle {
            id,
            commands: sender,
            control: control.clone(),
            reads: reads.clone(),
        },
        Inbox {
            id,
            commands: receiver,
            control,
            reads,
        },
    )
}

pub(super) fn bind(module: HostModule, inbox: Option<Inbox>) -> HostModule {
    let module = control::bind(module, inbox.as_ref().map(|inbox| inbox.control.clone()));
    let commands = inbox.map(|input| input.commands);
    module.async_function("nextCommand", move |_| {
        let rx = commands.clone();
        Ok(async move {
            // Headless checks and links can start the command loop but never receive keys.
            let Some(rx) = rx else {
                return std::future::pending().await;
            };
            rx.recv()
                .await
                .map(HostValue::Str)
                .map_err(|_| HostError::new("herdr-app is shutting down"))
        })
    })
}
