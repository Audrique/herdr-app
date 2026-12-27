use crate::{quickjs::ShellRuntime, view::spec::SpecArena};
use std::rc::Rc;

/// Nested recordings restore the interrupted render even on a JS exception.
pub(in crate::quickjs) struct TemporarySpecArena {
    runtime: Rc<ShellRuntime>,
    outer: Option<SpecArena>,
}

impl TemporarySpecArena {
    pub(in crate::quickjs) fn enter(runtime: &Rc<ShellRuntime>) -> Self {
        let outer = std::mem::take(&mut *runtime.arena.borrow_mut());
        Self {
            runtime: runtime.clone(),
            outer: Some(outer),
        }
    }

    pub(in crate::quickjs) fn finish(mut self) -> SpecArena {
        std::mem::replace(
            &mut *self.runtime.arena.borrow_mut(),
            self.outer.take().expect("temporary arena outer"),
        )
    }
}

impl Drop for TemporarySpecArena {
    fn drop(&mut self) {
        if let Some(outer) = self.outer.take() {
            *self.runtime.arena.borrow_mut() = outer;
        }
    }
}
