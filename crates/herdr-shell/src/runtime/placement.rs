//! One spelling for script validation, command dispatch and declaration output.
use gpui::Anchor;
use gpui_base::{Placement, dock::DockPlacement};

macro_rules! placements {
    ($ty:ident, $names:ident, $parse:ident, $($name:literal => $variant:ident),+ $(,)?) => {
        pub(crate) const $names: &[&str] = &[$($name),+];

        pub(crate) fn $parse(name: &str) -> Option<$ty> {
            match name {
                $($name => Some($ty::$variant),)+
                _ => None,
            }
        }
    };
}

placements!(Anchor, ANCHOR_NAMES, anchor_from_name,
    "top_left" => TopLeft,
    "top_right" => TopRight,
    "bottom_left" => BottomLeft,
    "bottom_right" => BottomRight,
    "top_center" => TopCenter,
    "bottom_center" => BottomCenter,
    "left_center" => LeftCenter,
    "right_center" => RightCenter,
);

placements!(DockPlacement, DOCK_PLACEMENTS, dock_placement,
    "center" => Center,
    "left" => Left,
    "right" => Right,
    "bottom" => Bottom,
);

placements!(Placement, SHEET_PLACEMENTS, sheet_placement,
    "left" => Left,
    "right" => Right,
    "top" => Top,
    "bottom" => Bottom,
);
