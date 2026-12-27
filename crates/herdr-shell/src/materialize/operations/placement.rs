use crate::runtime::value::Bridged;

/// Every anchor name a script may pass to `anchor(...)`, in the order
/// `gpui::Anchor` declares them.
///
/// Written out rather than derived: GPUI has no name table for `Anchor`, and
/// the script API is the snake_case spelling of the variant. One list serves
/// the parser below, the check the prelude makes at the call site, and the
/// union `gpui-kit.d.ts` declares — so the three cannot drift.
pub(crate) const ANCHOR_NAMES: [&str; 8] = [
    "top_left",
    "top_right",
    "bottom_left",
    "bottom_right",
    "top_center",
    "bottom_center",
    "left_center",
    "right_center",
];

/// The anchor a script named, or `None` if no variant spells it.
pub(crate) fn anchor_from_name(name: &str) -> Option<gpui::Anchor> {
    match name {
        "top_left" => Some(gpui::Anchor::TopLeft),
        "top_right" => Some(gpui::Anchor::TopRight),
        "bottom_left" => Some(gpui::Anchor::BottomLeft),
        "bottom_right" => Some(gpui::Anchor::BottomRight),
        "top_center" => Some(gpui::Anchor::TopCenter),
        "bottom_center" => Some(gpui::Anchor::BottomCenter),
        "left_center" => Some(gpui::Anchor::LeftCenter),
        "right_center" => Some(gpui::Anchor::RightCenter),
        _ => None,
    }
}

/// The dock command one chrome method names, or `None` for a method that is
/// not one.
///
/// Every one of them takes the dock handle first, because a command is resolved
/// against the contexts of *that* area — the script passes the container object
/// it was handed, and the prelude unpacks the handle out of it. What follows
/// names the container inside the area: a group's node or a dock's placement.
pub(in crate::materialize) fn is_dock_command(name: &str) -> bool {
    matches!(
        name,
        "select_tab"
            | "close_panel"
            | "toggle_zoom"
            | "drag_tab"
            | "drop_tab"
            | "toggle_dock"
            | "resize_dock"
    )
}

pub(in crate::materialize) fn dock_action(
    name: &str,
    args: &[Bridged],
) -> Option<crate::view::dock::DockAction> {
    use crate::view::dock::{DockAction, DockCommand};

    let number = |index: usize| args.get(index).and_then(|value| value.as_f32().ok());
    let handle = |index: usize| {
        args.get(index).and_then(|value| match value {
            Bridged::Number(raw) if *raw >= 0.0 => {
                Some(*raw as crate::runtime::entities::EntityHandle)
            }
            _ => None,
        })
    };
    let whole = |index: usize| {
        number(index)
            .filter(|value| *value >= 0.0)
            .map(|value| value as usize)
    };
    let text = |index: usize| args.get(index).and_then(|value| value.as_str().ok());

    let dock = handle(0)?;
    let node = || handle(1);

    let command = match name {
        "select_tab" => DockCommand::SelectTab {
            node: node()?,
            index: whole(2)?,
        },
        "close_panel" => DockCommand::ClosePanel {
            node: node()?,
            panel: handle(2)?,
        },
        "toggle_zoom" => DockCommand::ToggleGroupZoom { node: node()? },
        "drag_tab" => DockCommand::DragTab {
            node: node()?,
            index: whole(2)?,
        },
        // The one optional argument in the set: a tab bar that names no slot
        // means "append", which is what a drop past the last tab is.
        "drop_tab" => DockCommand::DropTab {
            node: node()?,
            index: whole(2),
        },
        "toggle_dock" => DockCommand::ToggleDock {
            placement: dock_placement(text(1)?)?,
        },
        "resize_dock" => DockCommand::ResizeDock {
            placement: dock_placement(text(1)?)?,
        },
        _ => return None,
    };

    Some(DockAction::new(dock, command))
}

/// The four regions of an area, spelled as the persisted layout spells them.
pub(crate) fn dock_placement(name: &str) -> Option<gpui_base::dock::DockPlacement> {
    use gpui_base::dock::DockPlacement;
    match name {
        "center" => Some(DockPlacement::Center),
        "left" => Some(DockPlacement::Left),
        "right" => Some(DockPlacement::Right),
        "bottom" => Some(DockPlacement::Bottom),
        _ => {
            tracing::error!(
                "`{name}` is not a dock placement; expected \"center\", \"left\", \"right\" or \"bottom\""
            );
            None
        }
    }
}
