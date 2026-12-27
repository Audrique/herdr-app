//! One closure per JS context. The helpers and accepted values stay private
//! to the installed methods, even when a mod modifies its global object.

use rquickjs::{Ctx, Function, Object, Result};

use crate::materialize::style;

const ELEMENT_METHOD_VALUES: &[(&str, &[&str])] = &[
    ("anchor", crate::runtime::placement::ANCHOR_NAMES),
    ("axis", &["horizontal", "vertical"]),
    ("mode", &["scrolling", "hover", "always"]),
    (
        "mouse_button",
        &["left", "right", "middle", "back", "forward"],
    ),
];

const INSTALL: &str = concat!(
    "(checkedMethods, nullary, indexes, parametric, behaviors, dockPlacements) => {\n",
    include_str!("elements/prototype.js"),
    include_str!("elements/lists.js"),
    include_str!("elements/validation.js"),
    include_str!("elements/motion.js"),
    include_str!("elements/layout.js"),
    include_str!("elements/drawing.js"),
    include_str!("handles.js"),
    include_str!("dock.js"),
    include_str!("views.js"),
    include_str!("window.js"),
    include_str!("context.js"),
    include_str!("exports.js"),
    "}",
);

const BEHAVIORS: &[&str] = &[
    "on_click",
    "on_link_click",
    "on_selection_change",
    "on_mouse_move",
    "on_window_mouse_move",
    "on_hover",
    "on_key_down",
    "on_key_up",
    "on_modifiers_changed",
    "on_mouse_down",
    "on_mouse_up",
    "on_window_mouse_up",
    "on_mouse_down_out",
    "on_drop",
    "on_scroll_wheel",
    "on_pinch",
    "on_action",
    "key_context",
    "aria_level",
    "keep_mounted",
    "on_item_click",
    "on_item_secondary_click",
    "on_change",
    "token",
    "on_token_click",
    "on_token_hover",
    "on_open_change",
    "on_confirm",
    "on_dismiss",
    "on_step",
    "disabled",
    "selectable",
    "highlight_range",
    "scrollable",
    "raw_html",
    "selected",
    "checked",
    "accessibility_label",
    "tooltip",
    "role",
    "aria_selected",
    "aria_active_descendant",
    "tab_index",
    "tab_stop",
    "href",
    "id",
    "overflow_scroll",
    "overflow_x_scroll",
    "overflow_y_scroll",
    "overflow_scrollbar",
    "overflow_x_scrollbar",
    "overflow_y_scrollbar",
    "viewport_from_layout",
    "controls_right",
    "on_resize",
    "on_size_change",
    "set_position",
    "pressed",
    "start",
    "value",
    "indeterminate",
    "row_count",
    "column_count",
    "open",
    "default_open",
    "overlay_closable",
    "with_item_to_measure_index",
];

pub(super) fn install(ctx: &Ctx<'_>) -> Result<()> {
    let methods = Object::new(ctx.clone())?;
    for &(name, values) in ELEMENT_METHOD_VALUES {
        methods.set(name, values.to_vec())?;
    }

    let (nullary, indexes): (Vec<_>, Vec<_>) = style::nullary_styles().into_iter().unzip();
    let parametric = style::param_styles().collect::<Vec<_>>();
    let install: Function = ctx.eval(INSTALL)?;
    install.call((
        methods,
        nullary,
        indexes,
        parametric,
        BEHAVIORS.to_vec(),
        crate::runtime::placement::DOCK_PLACEMENTS.to_vec(),
    ))
}

#[cfg(test)]
mod tests;
