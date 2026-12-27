use herdr_shell::{HostError, HostModule, HostValue};
use std::{cell::RefCell, collections::HashSet};

struct Destination {
    id: u64,
    name: String,
    tx: async_channel::Sender<String>,
}

#[derive(Default)]
struct Routes {
    destinations: Vec<Destination>,
    shown: HashSet<u64>,
}

thread_local! {
    static ROUTES: RefCell<Routes> = RefCell::default();
}

fn subscribe(id: u64, name: &str) -> async_channel::Receiver<String> {
    let (tx, rx) = async_channel::unbounded();
    ROUTES.with_borrow_mut(|routes| {
        routes.destinations.retain(|d| !d.tx.is_closed());
        routes.destinations.push(Destination {
            id,
            name: name.to_owned(),
            tx,
        });
    });
    rx
}

pub(super) fn bind(module: HostModule, route: Option<u64>, name: &str) -> HostModule {
    let commands = route.map(|id| subscribe(id, name));
    module.async_function("nextCommand", move |_| {
        let rx = commands.clone();
        Ok(async move {
            // Headless checks can start the command loop but never receive keys.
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

pub fn set_shown_copies(copies: HashSet<u64>) {
    ROUTES.with_borrow_mut(|routes| routes.shown = copies);
}

fn deliver(command: &str, accepts: impl Fn(&Destination, bool) -> bool) -> bool {
    ROUTES.with_borrow_mut(|routes| {
        let mut delivered = false;
        routes.destinations.retain(|d| {
            if accepts(d, routes.shown.contains(&d.id)) {
                delivered |= d.tx.try_send(command.to_owned()).is_ok();
            }
            !d.tx.is_closed()
        });
        delivered
    })
}

pub fn send_command(name: &str, command: &str) -> bool {
    deliver(command, |d, shown| shown && d.name == name)
}

pub fn send_command_to(copy: u64, command: &str) -> bool {
    deliver(command, |d, shown| shown && d.id == copy)
}

/// A hidden utility can keep the same JS instance. Release its editor guard
/// even if this session ended because another panel replaced it.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub fn browser_closed(copy: u64) {
    deliver("native-closed", |d, _| d.id == copy);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_copies_reclaims_closed_command_channels_without_dispatch() {
        let live = subscribe(1, "test");
        for copy in 2..102 {
            drop(subscribe(copy, "test"));
            ROUTES.with_borrow(|routes| assert!(routes.destinations.len() <= 2));
        }
        drop(live);
        let _last = subscribe(102, "test");
        ROUTES.with_borrow(|routes| assert_eq!(routes.destinations.len(), 1));
    }

    #[test]
    fn command_delivery_distinguishes_a_shown_copy_from_a_broadcast() {
        let first = subscribe(1, "same-mod");
        let second = subscribe(2, "same-mod");
        let hidden = subscribe(3, "same-mod");
        set_shown_copies([1, 2].into());
        assert!(send_command_to(2, "focus"));
        assert_eq!(second.try_recv().unwrap(), "focus");
        assert!(first.is_empty());
        assert!(hidden.is_empty());
        assert!(!send_command_to(3, "focus"));
        assert!(!send_command_to(99, "focus"));
        // Existing mod key bindings still broadcast to every shown copy.
        assert!(send_command("same-mod", "existing-key"));
        assert_eq!(first.try_recv().unwrap(), "existing-key");
        assert_eq!(second.try_recv().unwrap(), "existing-key");
        assert!(hidden.is_empty());
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        {
            browser_closed(3);
            assert_eq!(hidden.try_recv().unwrap(), "native-closed");
            assert!(first.is_empty() && second.is_empty());
        }
        set_shown_copies(Default::default());
    }
}
