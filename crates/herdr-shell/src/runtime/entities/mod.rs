//! Each runtime owns a handle namespace. A record always carries its
//! application and optional parent view, regardless of which control it stores.

mod controls;
mod release;
mod scroll;
mod subscriptions;
#[cfg(test)]
mod tests;
mod text;

use crate::{
    quickjs::ShellRuntime,
    runtime::ApplicationGeneration,
    view::{
        ScriptView,
        dock::{DockChromeSlots, DockContexts},
    },
};
use gpui::{Entity, EntityId, FocusHandle, Subscription};
use gpui_base::{
    CalendarState, OtpState, VirtualListScrollHandle,
    dock::DockArea,
    input::{EditorState, InputState, TextareaState},
    slider::SliderState,
};
pub(crate) use release::EntityRelease;
pub(crate) use scroll::PlainScrollHandle;
use std::{
    cell::Cell,
    collections::HashMap,
    rc::{Rc, Weak},
};
use subscriptions::OtpSubscription;
pub use subscriptions::{InputEventName, OtpEventName, SliderEventName};
pub(crate) use text::EditorOptions;

/// A script-visible reference to retained state.
///
/// The high [`STORE_SHIFT`] bits name the store, the low bits are a monotonic
/// id that is never reused. The 53-bit layout stays exactly representable by a
/// JavaScript number.
pub type EntityHandle = u64;

const STORE_SHIFT: u32 = 32;
const MAX_STORE_ID: u32 = (1 << 21) - 1;
const ENTITY_ID_MASK: u64 = u32::MAX as u64;
pub(crate) const MAX_LIVE_ENTITIES: usize = 10_000;

/// The runtime-wide retained-state budget is full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EntityLimitError;

enum Record {
    View {
        view: Entity<ScriptView>,
        runtime: Weak<ShellRuntime>,
    },
    // GPUI stops delivery when a subscription drops. Retain the listener as
    // long as the input, even when the script holds only the numeric handle.
    Input {
        state: Entity<InputState>,
        subscriptions: Vec<Subscription>,
    },
    Textarea {
        state: Entity<TextareaState>,
        subscriptions: Vec<Subscription>,
    },
    Editor {
        state: Entity<EditorState>,
        font_family: Option<String>,
        font_size: Option<f32>,
        subscriptions: Vec<Subscription>,
    },
    Calendar {
        state: Entity<CalendarState>,
        subscription: Option<Subscription>,
    },
    Slider {
        state: Entity<SliderState>,
        subscriptions: Vec<Subscription>,
    },
    Otp {
        state: Entity<OtpState>,
        subscriptions: HashMap<OtpEventName, OtpSubscription>,
    },
    Focus {
        handle: FocusHandle,
    },
    Dock {
        area: Entity<DockArea>,
        slots: Rc<DockChromeSlots>,
        contexts: Rc<DockContexts>,
        subscription: Option<Subscription>,
    },
    Scroll {
        handle: PlainScrollHandle,
        layout_scale: Cell<f32>,
    },
    VirtualScroll {
        handle: VirtualListScrollHandle,
        layout_scale: Cell<f32>,
    },
}

struct StoredRecord {
    record: Record,
    owner: Option<EntityId>,
    application: Option<Rc<ApplicationGeneration>>,
}

thread_local! {
    /// Handed out at construction so two stores never share an id. Thread-local
    /// because the VM and GPUI's `App` are both main-thread only.
    static NEXT_STORE_ID: Cell<u32> = const { Cell::new(0) };
}

pub struct EntityStore {
    id: u32,
    next_id: u32,
    records: HashMap<u32, StoredRecord>,
}

#[derive(Clone, Copy)]
pub(crate) struct EntityCheckpoint {
    next_id: u32,
}

impl EntityStore {
    pub fn try_new() -> Option<Self> {
        let id = NEXT_STORE_ID.with(|next| {
            let (id, following) = allocate_store_id(next.get())?;
            next.set(following);
            Some(id)
        })?;
        Some(Self {
            id,
            next_id: 0,
            records: HashMap::new(),
        })
    }

    pub(crate) fn create_view(
        &mut self,
        view: Entity<ScriptView>,
        application: Option<Rc<ApplicationGeneration>>,
        runtime: &Rc<ShellRuntime>,
    ) -> Result<EntityHandle, EntityLimitError> {
        self.retain(application, || Record::View {
            view,
            runtime: Rc::downgrade(runtime),
        })
    }

    pub(crate) fn view(&self, handle: EntityHandle) -> Option<Entity<ScriptView>> {
        match self.record(handle) {
            Some(Record::View { view, .. }) => Some(view.clone()),
            _ => None,
        }
    }

    fn handle(&self, id: u32) -> EntityHandle {
        (u64::from(self.id) << STORE_SHIFT) | u64::from(id)
    }

    fn entity_id(&self, handle: EntityHandle) -> Option<u32> {
        let store = (handle >> STORE_SHIFT) as u32;
        if store != self.id {
            tracing::error!(
                "entity handle {handle} belongs to store {store}, not to store {}",
                self.id
            );
            return None;
        }
        Some((handle & ENTITY_ID_MASK) as u32)
    }

    fn record(&self, handle: EntityHandle) -> Option<&Record> {
        self.records
            .get(&self.entity_id(handle)?)
            .map(|stored| &stored.record)
    }

    fn record_mut(&mut self, handle: EntityHandle) -> Option<&mut Record> {
        let id = self.entity_id(handle)?;
        self.records.get_mut(&id).map(|stored| &mut stored.record)
    }

    fn retain(
        &mut self,
        application: Option<Rc<ApplicationGeneration>>,
        build: impl FnOnce() -> Record,
    ) -> Result<EntityHandle, EntityLimitError> {
        // Check before allocating native state or installing listeners.
        if self.records.len() >= MAX_LIVE_ENTITIES {
            return Err(EntityLimitError);
        }
        let record = build();
        let id = self.next_id;
        self.next_id = self
            .next_id
            .checked_add(1)
            .expect("a shell runtime cannot create more than 2^32 retained entities");
        self.records.insert(
            id,
            StoredRecord {
                record,
                application,
                owner: crate::runtime::scope::current_view().map(|view| view.entity_id()),
            },
        );
        Ok(self.handle(id))
    }
}

fn allocate_store_id(next: u32) -> Option<(u32, u32)> {
    (next <= MAX_STORE_ID).then(|| (next, next + 1))
}
