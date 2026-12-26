use super::{ActiveCall, MaterializeRequest};
use anyhow::Context as _;
use gpui::{AnyElement, App, Window};
use std::cell::Cell;
use std::rc::Rc;

type BuildElement = dyn Fn(&mut Window, &mut App) -> anyhow::Result<AnyElement>;

#[derive(Clone)]
/// An owned, repeatable recipe for one element description.
///
/// Each build walks the frozen snapshot again. Clones share the same snapshot
/// lease and recursion guard, so deferred GPUI overlay callbacks never retain
/// an `AnyElement` built against an arena that has already been cleared.
pub struct ComponentElementFactory {
    build: Rc<BuildElement>,
    building: Rc<Cell<bool>>,
}

impl ComponentElementFactory {
    pub(crate) fn new(
        build: impl Fn(&mut Window, &mut App) -> anyhow::Result<AnyElement> + 'static,
    ) -> Self {
        Self {
            build: Rc::new(build),
            building: Rc::new(Cell::new(false)),
        }
    }

    pub fn build(&self, window: &mut Window, cx: &mut App) -> anyhow::Result<AnyElement> {
        let _call = ActiveCall::enter(
            &self.building,
            "component element factory is already building",
        )?;
        (self.build)(window, cx)
    }
}

impl<'a> MaterializeRequest<'a> {
    fn take_eager_slot(&mut self, name: &str) -> Option<AnyElement> {
        let index = self.slots.iter().position(|(held, _)| *held == name)?;
        if let Some(factory) = self
            .slot_factory_specs
            .iter()
            .position(|(held, _)| *held == name)
        {
            self.slot_factory_specs.remove(factory);
        }
        Some(self.slots.remove(index).1)
    }

    /// Missing slots return None. A slot that fails to build returns the build error.
    pub fn take_slot(&mut self, name: &str) -> anyhow::Result<Option<AnyElement>> {
        if let Some(element) = self.take_eager_slot(name) {
            return Ok(Some(element));
        }
        if !self
            .slot_factory_specs
            .iter()
            .any(|(held, _)| *held == name)
        {
            return Ok(None);
        }
        // Checked before the factory is consumed. Taking it first and then
        // failing to find the render authority would drop the script's element
        // and leave `unread_parts` with nothing left to report.
        anyhow::ensure!(
            self.window.is_some() && self.cx.is_some(),
            "the `{name}` slot is deferred and needs render Window and App authority to build"
        );
        let Some(factory) = self.take_slot_factory(name) else {
            return Ok(None);
        };
        let (Some(window), Some(cx)) = (self.window.as_deref_mut(), self.cx.as_deref_mut()) else {
            anyhow::bail!("the `{name}` slot lost its render authority");
        };
        factory
            .build(window, cx)
            .map(Some)
            .with_context(|| format!("failed to materialize the `{name}` slot"))
    }

    /// Takes the next named slot as a repeatable owned factory.
    ///
    /// Factory and eager access are exclusive: taking either representation
    /// consumes the matching slot from the other lane as well. Repeated names
    /// are returned in script order.
    pub fn take_slot_factory(&mut self, name: &str) -> Option<ComponentElementFactory> {
        let index = self
            .slot_factory_specs
            .iter()
            .position(|(held, _)| *held == name)?;
        if let Some(eager) = self.slots.iter().position(|(held, _)| *held == name) {
            self.slots.remove(eager);
        }
        let (_, spec) = self.slot_factory_specs.remove(index);
        Some((self.make_slot_factory)(spec))
    }

    /// Takes all slots with `name`, preserving script order.
    pub fn take_slots(&mut self, name: &str) -> Vec<AnyElement> {
        std::iter::from_fn(|| self.take_eager_slot(name)).collect()
    }

    /// Eager and deferred access consume the same slot in script order.
    pub fn take_slot_factories(&mut self, name: &str) -> Vec<ComponentElementFactory> {
        std::iter::from_fn(|| self.take_slot_factory(name)).collect()
    }
}
