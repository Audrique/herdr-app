use super::{ApplicationGeneration, EntityHandle, EntityLimitError, EntityStore, Record};

use gpui_base::{ScrollbarHandle, VirtualListScrollHandle};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
#[derive(Clone, Copy)]
pub(crate) struct ScrollRequest {
    pub(crate) index: usize,
    /// Explicit script pixel offset into a measured row. Omit for a reveal.
    pub(crate) offset: Option<f32>,
}

/// A pending reveal and the position of the last area to use this handle.
/// Measured lists keep their own GPUI state, shared with the named scrollbar.
#[derive(Clone, Default)]
pub(crate) struct PlainScrollHandle {
    pub(crate) handle: gpui::ScrollHandle,
    pub(crate) pending: Rc<Cell<Option<ScrollRequest>>>,
    measured: Rc<RefCell<Option<gpui::ListState>>>,
}

impl PlainScrollHandle {
    pub(crate) fn request(&self, index: usize, offset: Option<f32>) {
        self.pending.set(Some(ScrollRequest { index, offset }));
    }

    pub(crate) fn list_position(
        &self,
        item: Option<usize>,
        scale: f32,
    ) -> Option<(usize, f64, f64)> {
        use crate::runtime::value::script_px;

        // Item callbacks run with GPUI's list state mutably borrowed.
        if crate::runtime::scope::current_phase() == Some(crate::runtime::scope::ScopePhase::Layout)
        {
            return None;
        }
        let measured = self.measured.borrow();
        let state = measured.as_ref()?;
        let index = item.unwrap_or_else(|| state.logical_scroll_top().item_ix);
        if index >= state.item_count() {
            return None;
        }
        let bounds = state.bounds_for_item(index)?;
        let viewport = state.viewport_bounds();
        if bounds.top() >= viewport.bottom() || bounds.bottom() <= viewport.top() {
            return None;
        }
        Some((
            index,
            script_px(viewport.top() - bounds.top(), scale),
            script_px(bounds.size.height, scale),
        ))
    }

    fn with_position<R>(&self, read: impl FnOnce(&dyn ScrollbarHandle) -> R) -> R {
        let measured = self.measured.borrow();
        if let Some(state) = measured.as_ref() {
            // GPUI mutably borrows the list during its item callbacks. A
            // geometry read there must never reenter that borrow.
            if crate::runtime::scope::current_phase()
                == Some(crate::runtime::scope::ScopePhase::Layout)
            {
                return read(&gpui::ScrollHandle::default());
            }
            return read(state);
        }
        read(&self.handle)
    }
}

impl ScrollbarHandle for PlainScrollHandle {
    fn viewport_bounds(&self) -> gpui::Bounds<gpui::Pixels> {
        self.with_position(|position| position.viewport_bounds())
    }

    fn offset(&self) -> gpui::Point<gpui::Pixels> {
        self.with_position(|position| position.offset())
    }

    fn set_offset(&self, offset: gpui::Point<gpui::Pixels>) {
        self.with_position(|position| position.set_offset(offset))
    }

    fn content_size(&self) -> gpui::Size<gpui::Pixels> {
        self.with_position(|position| position.content_size())
    }
}

impl EntityStore {
    pub(crate) fn create_scroll(
        &mut self,
        application: Option<Rc<ApplicationGeneration>>,
    ) -> Result<EntityHandle, EntityLimitError> {
        self.retain(application, || Record::Scroll {
            handle: PlainScrollHandle::default(),
            layout_scale: Cell::new(1.0),
        })
    }

    pub(crate) fn scroll(&self, handle: EntityHandle) -> Option<PlainScrollHandle> {
        match self.record(handle) {
            Some(Record::Scroll { handle, .. }) => Some(handle.clone()),
            _ => None,
        }
    }

    pub fn create_virtual_scroll(
        &mut self,
        application: Option<Rc<ApplicationGeneration>>,
    ) -> Result<EntityHandle, EntityLimitError> {
        self.retain(application, || Record::VirtualScroll {
            handle: VirtualListScrollHandle::new(),
            layout_scale: Cell::new(1.0),
        })
    }

    pub fn virtual_scroll(&self, handle: EntityHandle) -> Option<VirtualListScrollHandle> {
        match self.record(handle) {
            Some(Record::VirtualScroll { handle, .. }) => Some(handle.clone()),
            _ => None,
        }
    }

    pub(crate) fn record_scroll_layout(&self, handle: EntityHandle) {
        if let Some(Record::Scroll { handle, .. }) = self.record(handle) {
            handle.measured.borrow_mut().take();
        }
        if let Some((_, scale)) = self.scroll_geometry(handle) {
            scale.set(crate::runtime::value::pixel_scale());
        }
    }

    pub(crate) fn track_list(
        &self,
        id: EntityHandle,
        state: &gpui::ListState,
    ) -> Option<ScrollRequest> {
        let Some(Record::Scroll {
            handle,
            layout_scale,
            ..
        }) = self.record(id)
        else {
            tracing::warn!("list.track_scroll expects a live ScrollHandle");
            return None;
        };
        layout_scale.set(crate::runtime::value::pixel_scale());
        *handle.measured.borrow_mut() = Some(state.clone());
        handle.pending.take()
    }

    pub(crate) fn scroll_geometry(
        &self,
        handle: EntityHandle,
    ) -> Option<(&dyn ScrollbarHandle, &Cell<f32>)> {
        match self.record(handle)? {
            Record::Scroll {
                handle,
                layout_scale,
                ..
            } => Some((handle, layout_scale)),
            Record::VirtualScroll {
                handle,
                layout_scale,
                ..
            } => Some((handle, layout_scale)),
            _ => None,
        }
    }
}
