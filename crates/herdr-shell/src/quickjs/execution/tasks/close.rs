use super::{Registry, Task};
use crate::quickjs::ShellRuntime;
use std::rc::Rc;

pub(super) type ClosingPoll = Box<dyn FnMut(&Rc<ShellRuntime>) -> bool>;

/// During quit GPUI destroys windows before polling foreground futures.
/// Pump the closing runtime's pending host calls while its window is live.
pub(in crate::quickjs) struct SynchronousClose<'a>(&'a Registry);

impl Registry {
    pub(in crate::quickjs) fn begin_close(&self) -> SynchronousClose<'_> {
        let mut pending = self.closing.borrow_mut();
        assert!(pending.is_none(), "nested synchronous close");
        *pending = Some(Vec::new());
        SynchronousClose(self)
    }

    pub(super) fn on_poll(&self, poll: impl FnMut(&Rc<ShellRuntime>) -> bool + 'static) {
        self.closing
            .borrow_mut()
            .as_mut()
            .expect("synchronous close scope")
            .push(Box::new(poll));
    }
}

impl ShellRuntime {
    pub(in crate::quickjs) fn poll_synchronous_close(self: &Rc<Self>) {
        let Some(mut pending) = self.tasks.closing.borrow_mut().as_mut().map(std::mem::take) else {
            return;
        };
        // Polling a promise may enqueue the next step of the same close.
        pending.retain_mut(|poll| !poll(self));
        if let Some(slot) = self.tasks.closing.borrow_mut().as_mut() {
            slot.extend(pending);
        }
    }
}

impl Task {
    pub(super) fn closing_runtime(&self) -> Option<Rc<ShellRuntime>> {
        self.runtime
            .upgrade()
            .filter(|runtime| runtime.tasks.closing.borrow().is_some())
    }
}

impl Drop for SynchronousClose<'_> {
    fn drop(&mut self) {
        self.0.closing.take();
    }
}
