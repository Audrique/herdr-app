use super::{ApplicationGeneration, EntityHandle, EntityLimitError, EntityStore, Record};

use crate::view::dock::{DockChromeSlots, DockContexts, ScriptDockSkin};
use gpui::{App, AppContext as _, Entity, FocusHandle, Window};
use gpui_base::{CalendarState, OtpState, dock::DockArea, slider::SliderState};
use std::{collections::HashMap, rc::Rc};
impl EntityStore {
    pub fn create_slider(
        &mut self,
        slider: SliderState,
        application: Option<Rc<ApplicationGeneration>>,
        cx: &mut App,
    ) -> Result<EntityHandle, EntityLimitError> {
        self.retain(application, || {
            let state = cx.new(|_| slider);
            Record::Slider {
                state,
                subscriptions: Vec::new(),
            }
        })
    }

    pub fn slider(&self, handle: EntityHandle) -> Option<Entity<SliderState>> {
        match self.record(handle) {
            Some(Record::Slider { state, .. }) => Some(state.clone()),
            _ => None,
        }
    }

    pub fn create_otp(
        &mut self,
        length: usize,
        value: Option<String>,
        masked: bool,
        application: Option<Rc<ApplicationGeneration>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<EntityHandle, EntityLimitError> {
        self.retain(application, || {
            let state = cx.new(|cx| {
                let state = OtpState::new(length, window, cx).masked(masked);
                match value {
                    Some(value) => state.default_value(value),
                    None => state,
                }
            });

            Record::Otp {
                state,
                subscriptions: HashMap::new(),
            }
        })
    }

    pub fn otp(&self, handle: EntityHandle) -> Option<Entity<OtpState>> {
        match self.record(handle) {
            Some(Record::Otp { state, .. }) => Some(state.clone()),
            _ => None,
        }
    }

    pub fn create_calendar(
        &mut self,
        application: Option<Rc<ApplicationGeneration>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<EntityHandle, EntityLimitError> {
        self.retain(application, || {
            let state = cx.new(|cx| CalendarState::new(window, cx));
            Record::Calendar {
                state,
                subscription: None,
            }
        })
    }

    pub fn calendar(&self, handle: EntityHandle) -> Option<Entity<CalendarState>> {
        match self.record(handle) {
            Some(Record::Calendar { state, .. }) => Some(state.clone()),
            _ => None,
        }
    }

    pub fn create_focus(
        &mut self,
        application: Option<Rc<ApplicationGeneration>>,
        cx: &mut App,
    ) -> Result<EntityHandle, EntityLimitError> {
        self.retain(application, || Record::Focus {
            handle: cx.focus_handle(),
        })
    }

    pub fn focus(&self, handle: EntityHandle) -> Option<FocusHandle> {
        match self.record(handle) {
            Some(Record::Focus { handle }) => Some(handle.clone()),
            _ => None,
        }
    }

    pub(crate) fn create_dock(
        &mut self,
        id: &str,
        version: Option<usize>,
        skin: ScriptDockSkin,
        application: Option<Rc<ApplicationGeneration>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<EntityHandle, EntityLimitError> {
        self.retain(application, || {
            let contexts = skin.contexts();
            let slots = skin.slots();
            let id = id.to_owned();
            let area =
                cx.new(|cx| DockArea::new(id, version, window, cx).with_renderer(Rc::new(skin)));
            Record::Dock {
                area,
                slots,
                contexts,
                subscription: None,
            }
        })
    }

    pub(crate) fn dock(&self, handle: EntityHandle) -> Option<Entity<DockArea>> {
        match self.record(handle) {
            Some(Record::Dock { area, .. }) => Some(area.clone()),
            _ => None,
        }
    }

    pub(crate) fn dock_slots(&self, handle: EntityHandle) -> Option<Rc<DockChromeSlots>> {
        match self.record(handle) {
            Some(Record::Dock { slots, .. }) => Some(slots.clone()),
            _ => None,
        }
    }

    pub(crate) fn dock_contexts(&self, handle: EntityHandle) -> Option<Rc<DockContexts>> {
        match self.record(handle) {
            Some(Record::Dock { contexts, .. }) => Some(contexts.clone()),
            _ => None,
        }
    }
}
