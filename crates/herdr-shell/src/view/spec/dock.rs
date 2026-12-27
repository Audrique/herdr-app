use super::methods::DockMethod;
use crate::runtime::{entities::EntityHandle, placement::dock_placement, value::Bridged};
use gpui_base::dock::DockPlacement;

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

/// One command together with the area it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DockAction {
    pub(crate) dock: EntityHandle,
    pub(crate) command: DockCommand,
}

impl DockAction {
    pub(crate) fn parse(name: DockMethod, args: &[Bridged]) -> Result<Self, &'static str> {
        let handle = |index: usize| {
            args.get(index)
                .and_then(Bridged::unsigned)
                .ok_or("expected a non-negative integer")
        };
        let index = || usize::try_from(handle(2)?).map_err(|_| "tab index is too large");
        let placement = || {
            args.get(1)
                .and_then(|v| v.as_str().ok())
                .and_then(dock_placement)
                .ok_or("unknown dock placement")
        };
        let command = match name {
            DockMethod::SelectTab => DockCommand::SelectTab {
                node: handle(1)?,
                index: index()?,
            },
            DockMethod::ClosePanel => DockCommand::ClosePanel {
                node: handle(1)?,
                panel: handle(2)?,
            },
            DockMethod::ToggleZoom => DockCommand::ToggleGroupZoom { node: handle(1)? },
            DockMethod::DragTab => DockCommand::DragTab {
                node: handle(1)?,
                index: index()?,
            },
            DockMethod::DropTab => DockCommand::DropTab {
                node: handle(1)?,
                index: match args.get(2) {
                    None | Some(Bridged::Nil) => None,
                    _ => Some(index()?),
                },
            },
            DockMethod::ToggleDock => DockCommand::ToggleDock {
                placement: placement()?,
            },
            DockMethod::ResizeDock => DockCommand::ResizeDock {
                placement: placement()?,
            },
        };
        Ok(Self {
            dock: handle(0)?,
            command,
        })
    }
}
