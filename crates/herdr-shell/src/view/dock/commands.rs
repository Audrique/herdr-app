use crate::runtime::{entities::EntityHandle, placement::dock_placement, value::Bridged};
use gpui::{Context, Empty, IntoElement, Render, Window};
use gpui_base::dock::{DockContext, DockPlacement, TabGroupContext};
use std::{cell::RefCell, collections::HashMap};

/// Native handlers exist only for the current frame. The script paints a
/// command with an id, then the event pass resolves it against this table.
#[derive(Default)]
pub(crate) struct DockContexts {
    tab_groups: RefCell<HashMap<u64, TabGroupContext>>,
    docks: RefCell<HashMap<DockPlacement, DockContext>>,
}

impl DockContexts {
    pub(crate) fn clear(&self) {
        self.tab_groups.borrow_mut().clear();
        self.docks.borrow_mut().clear();
    }

    pub(super) fn record_tab_group(&self, group: &TabGroupContext) {
        self.tab_groups
            .borrow_mut()
            .insert(group.node().as_u64(), group.clone());
    }

    pub(super) fn record_dock(&self, dock: &DockContext) {
        self.docks
            .borrow_mut()
            .insert(dock.placement(), dock.clone());
    }

    pub(crate) fn tab_group(&self, node: u64) -> Option<TabGroupContext> {
        self.tab_groups.borrow().get(&node).cloned()
    }

    pub(crate) fn dock(&self, placement: DockPlacement) -> Option<DockContext> {
        self.docks.borrow().get(&placement).cloned()
    }
}

/// No script callbacks are retained by a tab across repaints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DockCommand {
    /// Display the tab at this position in its group.
    SelectTab { node: u64, index: usize },
    /// Close this panel, if its group allows it.
    ClosePanel { node: u64, panel: u64 },
    /// Zoom this group in, or back out.
    ToggleGroupZoom { node: u64 },
    /// Make this tab a drag source carrying base's own panel payload.
    DragTab { node: u64, index: usize },
    /// Accept a dragged panel here. `index` is the slot it lands in, or `None`
    /// to append.
    DropTab { node: u64, index: Option<usize> },
    /// Open or close this dock.
    ToggleDock { placement: DockPlacement },
    /// Drag this dock's edge. Base clamps the size it is given.
    ResizeDock { placement: DockPlacement },
}

/// Only the edge being dragged handles the native resize gesture.
#[derive(Clone, Copy)]
pub(crate) struct ResizingDock(pub(crate) DockPlacement);

impl Render for ResizingDock {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// One command together with the area it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DockAction {
    pub(crate) dock: EntityHandle,
    pub(crate) command: DockCommand,
}

impl DockAction {
    /// Unknown names are unrelated behaviors. A malformed dock action is an
    /// error so an invalid tab or target cannot be silently reinterpreted.
    pub(crate) fn parse(name: &str, args: &[Bridged]) -> Result<Option<Self>, &'static str> {
        let handle = |index: usize| match args.get(index) {
            Some(Bridged::Number(raw))
                if raw.fract() == 0.0 && (0.0..=9_007_199_254_740_991.0).contains(raw) =>
            {
                Ok(*raw as u64)
            }
            _ => Err("expected a non-negative integer"),
        };
        let index = || usize::try_from(handle(2)?).map_err(|_| "tab index is too large");
        let placement = || {
            args.get(1)
                .and_then(|v| v.as_str().ok())
                .and_then(dock_placement)
                .ok_or("unknown dock placement")
        };
        let command = match name {
            "select_tab" => DockCommand::SelectTab {
                node: handle(1)?,
                index: index()?,
            },
            "close_panel" => DockCommand::ClosePanel {
                node: handle(1)?,
                panel: handle(2)?,
            },
            "toggle_zoom" => DockCommand::ToggleGroupZoom { node: handle(1)? },
            "drag_tab" => DockCommand::DragTab {
                node: handle(1)?,
                index: index()?,
            },
            "drop_tab" => DockCommand::DropTab {
                node: handle(1)?,
                index: match args.get(2) {
                    None | Some(Bridged::Nil) => None,
                    _ => Some(index()?),
                },
            },
            "toggle_dock" => DockCommand::ToggleDock {
                placement: placement()?,
            },
            "resize_dock" => DockCommand::ResizeDock {
                placement: placement()?,
            },
            _ => return Ok(None),
        };
        Ok(Some(Self {
            dock: handle(0)?,
            command,
        }))
    }
}
