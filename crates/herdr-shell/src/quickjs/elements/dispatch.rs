use crate::quickjs::elements::arguments::finite_whole_number;

use crate::ComponentArgument;
use crate::host::capability::is_openable_url;
use crate::materialize::style;
use crate::quickjs::ShellRuntime;
use crate::quickjs::elements::arguments::{Arguments, finite_number};
use crate::runtime::scope::ScopePhase;
use crate::runtime::{CallbackEntry, scope};
use crate::view::spec::{SpecId, SpecOp};
use rquickjs::{Ctx, Exception, Result as JsResult};

/// The recorded op name for a method that takes one handler and nothing else.
///
/// The list the `apply` arm matches on, in a form the template path can reach
/// too: a slot in a handler position has to record the same `SpecOp::Callback`
/// name the ordinary path would, and two copies of this list would drift.
pub(in crate::quickjs) fn callback_op_name(method: &str) -> Option<&'static str> {
    Some(match method {
        "on_click" => "on_click",
        "on_link_click" => "on_link_click",
        "on_selection_change" => "on_selection_change",
        "on_mouse_move" => "on_mouse_move",
        "on_window_mouse_move" => "on_window_mouse_move",
        "on_hover" => "on_hover",
        "on_key_down" => "on_key_down",
        "on_key_up" => "on_key_up",
        "on_modifiers_changed" => "on_modifiers_changed",
        "on_mouse_down_out" => "on_mouse_down_out",
        "on_drop" => "on_drop",
        "on_scroll_wheel" => "on_scroll_wheel",
        "on_pinch" => "on_pinch",
        "on_item_click" => "on_item_click",
        "on_item_secondary_click" => "on_item_secondary_click",
        "on_resize" => "on_resize",
        "on_size_change" => "on_size_change",
        "tab_bar" => "tab_bar",
        "empty_group" => "empty_group",
        "drop_indicator" => "drop_indicator",
        "dock" => "dock",
        "on_change" => "on_change",
        "token" => "token",
        "on_token_click" => "on_token_click",
        "on_token_hover" => "on_token_hover",
        "on_confirm" => "on_confirm",
        "on_dismiss" => "on_dismiss",
        "on_step" => "on_step",
        "on_open_change" => "on_open_change",
        _ => return None,
    })
}

pub(in crate::quickjs) fn unknown_method(name: &str) -> String {
    match style::suggest(name) {
        Some(candidate) => format!("unknown element method `{name}` (did you mean `{candidate}`?)"),
        None => format!(
            "unknown element method `{name}`; it is neither a style method nor one of \
             child, children, when, on_click, on_change, disabled, selected, checked, \
             overflow_scroll, overflow_x_scroll, overflow_y_scroll, overflow_scrollbar, \
             overflow_x_scrollbar, overflow_y_scrollbar"
        ),
    }
}

impl ShellRuntime {
    pub(in crate::quickjs) fn apply(
        &self,
        ctx: &Ctx<'_>,
        id: SpecId,
        method: &str,
        args: Arguments,
    ) -> JsResult<()> {
        // A sentinel among the arguments means this call is being recorded into
        // a template rather than into a description, and the position it landed
        // in is a slot. Checked before the dispatch below because the ordinary
        // path would reject the sentinel as neither a value nor a function.
        if let Some((position, argument)) = args.first_slot() {
            if self.is_registered_component(id) {
                return Err(Exception::throw_type(
                    ctx,
                    &format!(
                        "`{method}` cannot take a template argument yet; registered component methods are validated when their values are recorded"
                    ),
                ));
            }
            return self.apply_slot(ctx, id, method, position, argument);
        }

        let registered_method = self.registered_method_descriptor(id, method);
        // The declarations withhold these from a registered component that does
        // not declare them, so the two lists must agree — see the test below.
        let registered_common_behavior =
            crate::components::registry::REGISTERED_COMMON_BEHAVIORS.contains(&method);
        let registered_common_slot = matches!(
            method,
            "content"
                | "trigger"
                | "input"
                | "decrement_button"
                | "increment_button"
                | "image"
                | "fallback"
                | "header"
                | "footer"
                | "panel"
        );
        if registered_common_behavior
            && self.is_registered_component(id)
            && registered_method.is_none()
        {
            return Err(Exception::throw_type(ctx, &unknown_method(method)));
        }
        if registered_common_behavior && let Some(descriptor) = registered_method.as_ref() {
            self.arena
                .borrow()
                .check_live(id)
                .map_err(|error| Exception::throw_type(ctx, &error.to_string()))?;
            let mut callback = None;
            self.component_payload_transaction(
                ctx,
                descriptor.name(),
                descriptor.arguments(),
                &args,
                |arguments| {
                    if method == "on_click"
                        && let [ComponentArgument::Callback(id)] = arguments
                    {
                        callback = Some(*id);
                    }
                    descriptor.record(arguments)
                },
            )?;
            if method == "on_click" {
                let callback = callback.ok_or_else(|| {
                    Exception::throw_type(
                        ctx,
                        "on_click descriptor must declare exactly one callback argument",
                    )
                })?;
                return self.push_op_checked(
                    ctx,
                    self.push_op(id, SpecOp::Callback("on_click", callback)),
                );
            }
        }
        if !registered_common_behavior && let Some(descriptor) = registered_method {
            self.arena
                .borrow()
                .check_live(id)
                .map_err(|error| Exception::throw_type(ctx, &error.to_string()))?;
            let payload = self.component_payload_transaction(
                ctx,
                descriptor.name(),
                descriptor.arguments(),
                &args,
                |arguments| descriptor.record(arguments),
            )?;
            return self.push_op_checked(
                ctx,
                self.push_op(
                    id,
                    SpecOp::RegisteredMethod(crate::RecordedComponentMethod::new(
                        descriptor.name(),
                        payload,
                    )),
                ),
            );
        }
        if self.is_registered_component(id)
            && !registered_common_behavior
            && !registered_common_slot
        {
            return Err(Exception::throw_type(ctx, &unknown_method(method)));
        }

        match method {
            "child" => {
                let child = args
                    .first_value()
                    .and_then(|value| value.as_f32().ok())
                    .ok_or_else(|| {
                        Exception::throw_type(ctx, "child(element) expects an element")
                    })? as SpecId;
                self.attach(ctx, id, child)
            }
            "content" | "trigger" | "input" | "decrement_button" | "increment_button" | "image"
            | "fallback" | "header" | "footer" | "panel" => {
                let element = args
                    .first_value()
                    .and_then(|value| value.as_f32().ok())
                    .ok_or_else(|| {
                        Exception::throw_type(ctx, &format!("{method}(element) expects an element"))
                    })? as SpecId;
                self.fill_slot(ctx, id, method, element)
            }
            // The script's own name for an action, plus the handler. It is not
            // a `Callback` op because the name is discovered at run time and a
            // `Callback` holds a `&'static str`; see `SpecOp::ActionCallback`.
            "on_action" => {
                if scope::current_phase() == Some(ScopePhase::Layout)
                    && !self.interactive_inline_layout.get()
                {
                    return Err(Exception::throw_type(
                        ctx,
                        "`on_action` cannot be registered from a virtual list's item \
                         renderer: the rows are rebuilt every frame, so a handler \
                         registered there would pile up for as long as the view stood",
                    ));
                }
                let action = args
                    .first_value()
                    .and_then(|value| value.as_str().ok().map(str::to_owned))
                    .filter(|action| !action.is_empty())
                    .ok_or_else(|| {
                        Exception::throw_type(
                            ctx,
                            "on_action(action, handler) expects the action's name first, \
                             as a non-empty string",
                        )
                    })?;
                let saved = args.handler_at(1).ok_or_else(|| {
                    Exception::throw_type(
                        ctx,
                        "on_action(action, handler) expects a function second",
                    )
                })?;
                let callback = self.callbacks.borrow_mut().push(CallbackEntry {
                    value: saved,
                    view: scope::current_view().map(|view| view.downgrade()),
                    application: scope::current_application_generation(),
                    registered_in: scope::current_generation(),
                });
                self.push_op_checked(
                    ctx,
                    self.push_op(id, SpecOp::ActionCallback(action.into(), callback)),
                )
            }
            // The only two element methods that take an argument *and* a
            // handler. The button is folded into the recorded op name — three
            // fixed names GPUI's own `MouseButton` maps onto — so the op stays
            // the `(&'static str, CallbackId)` pair every other callback uses.
            "on_mouse_down" | "on_mouse_up" | "on_window_mouse_up" => {
                if scope::current_phase() == Some(ScopePhase::Layout)
                    && !self.interactive_inline_layout.get()
                {
                    return Err(Exception::throw_type(
                        ctx,
                        &format!(
                            "`{method}` cannot be registered from a virtual list's item \
                             renderer: the rows are rebuilt every frame, so a handler \
                             registered there would pile up for as long as the view stood"
                        ),
                    ));
                }
                let button = args
                    .first_value()
                    .and_then(|value| value.as_str().ok().map(str::to_owned))
                    .ok_or_else(|| {
                        Exception::throw_type(
                            ctx,
                            &format!(
                                "{method}(button, handler) expects a button first: \
                                 \"left\", \"right\", \"middle\", \"back\" or \"forward\""
                            ),
                        )
                    })?;
                let saved = args.handler_at(1).ok_or_else(|| {
                    Exception::throw_type(
                        ctx,
                        &format!("{method}(button, handler) expects a function second"),
                    )
                })?;
                let name = match (method, button.as_str()) {
                    ("on_mouse_down", "left") => "on_mouse_down_left",
                    ("on_mouse_down", "right") => "on_mouse_down_right",
                    ("on_mouse_down", "middle") => "on_mouse_down_middle",
                    ("on_mouse_up", "left") => "on_mouse_up_left",
                    ("on_mouse_up", "right") => "on_mouse_up_right",
                    ("on_mouse_up", "middle") => "on_mouse_up_middle",
                    ("on_window_mouse_up", "left") => "on_window_mouse_up_left",
                    ("on_window_mouse_up", "right") => "on_window_mouse_up_right",
                    ("on_window_mouse_up", "middle") => "on_window_mouse_up_middle",
                    // HERDR: the mouse's side buttons.
                    ("on_mouse_down", "back") => "on_mouse_down_back",
                    ("on_mouse_down", "forward") => "on_mouse_down_forward",
                    ("on_mouse_up", "back") => "on_mouse_up_back",
                    ("on_mouse_up", "forward") => "on_mouse_up_forward",
                    ("on_window_mouse_up", "back") => "on_window_mouse_up_back",
                    ("on_window_mouse_up", "forward") => "on_window_mouse_up_forward",
                    (_, other) => {
                        return Err(Exception::throw_type(
                            ctx,
                            &format!(
                                "`{other}` is not a mouse button; expected \
                                 \"left\", \"right\", \"middle\", \"back\" or \"forward\""
                            ),
                        ));
                    }
                };
                let callback = self.callbacks.borrow_mut().push(CallbackEntry {
                    value: saved,
                    view: scope::current_view().map(|view| view.downgrade()),
                    application: scope::current_application_generation(),
                    registered_in: scope::current_generation(),
                });
                self.push_op_checked(ctx, self.push_op(id, SpecOp::Callback(name, callback)))
            }
            "on_click"
            | "on_link_click"
            | "on_selection_change"
            | "on_resize"
            | "on_size_change"
            | "on_change"
            | "token"
            | "on_token_click"
            | "on_token_hover"
            | "on_open_change"
            | "on_confirm"
            | "on_dismiss"
            | "on_step"
            | "on_item_click"
            | "on_item_secondary_click"
            | "on_mouse_move"
            | "on_window_mouse_move"
            | "on_hover"
            | "on_key_down"
            | "on_key_up"
            | "on_modifiers_changed"
            | "on_mouse_down_out"
            | "on_drop"
            | "on_scroll_wheel"
            | "on_pinch"
            | "tab_bar"
            | "empty_group"
            | "drop_indicator"
            | "dock" => {
                // A handler registered from inside a virtual list's item
                // renderer has nowhere to live. Callbacks belong to the
                // snapshot that registered them and are retired with it; the
                // snapshot outlives thousands of frames, while the rows are
                // rebuilt on every one — so twenty handlers a frame would
                // accumulate, unreachable and unreleased, for as long as the
                // description stood. Refused where it was written rather than
                // leaked quietly. `on_item_click` on the list is the one
                // handler that covers the rows, and it is registered from
                // `render()` like every other.
                if scope::current_phase() == Some(ScopePhase::Layout)
                    && !self.interactive_inline_layout.get()
                {
                    return Err(Exception::throw_type(
                        ctx,
                        &format!(
                            "`{method}` cannot be registered from a virtual list's item \
                             renderer: the rows are rebuilt every frame, so a handler \
                             registered there would pile up for as long as the view stood. \
                             Use `on_item_click((key, cx) => ...)` or \
                             `on_item_secondary_click((key, event, cx) => ...)` on the list \
                             itself, and read the row out of your own data with the stable key \
                             it gives you"
                        ),
                    ));
                }
                let saved = args.first_handler().ok_or_else(|| {
                    Exception::throw_type(ctx, &format!("{method}(handler) expects a function"))
                })?;
                let callback = self.callbacks.borrow_mut().push(CallbackEntry {
                    value: saved,
                    view: scope::current_view().map(|view| view.downgrade()),
                    application: scope::current_application_generation(),
                    registered_in: scope::current_generation(),
                });
                let name = callback_op_name(method).expect("this arm's own list");
                self.push_op_checked(ctx, self.push_op(id, SpecOp::Callback(name, callback)))
            }
            "disabled"
            | "selectable"
            | "highlight_range"
            | "scrollable"
            | "raw_html"
            | "selected"
            | "checked"
            | "accessibility_label"
            | "tooltip"
            | "role"
            | "aria_selected"
            | "aria_active_descendant"
            | "track_focus"
            | "track_scroll"
            | "with_item_to_measure_index"
            | "content_focus_handle"
            | "key_context"
            | "aria_level"
            | "keep_mounted"
            | "tab_index"
            | "tab_stop"
            | "href"
            | "drag_paths"
            | "id"
            | "overflow_scroll"
            | "overflow_x_scroll"
            | "overflow_y_scroll"
            | "overflow_scrollbar"
            | "overflow_x_scrollbar"
            | "overflow_y_scrollbar"
            | "mode"
            | "scroll_size"
            | "viewport_from_layout"
            | "controls_right"
            | "panel_visible"
            | "panel_size"
            | "size_range"
            | "set_position"
            | "pressed"
            | "start"
            | "value"
            | "indeterminate"
            | "axis"
            | "row_count"
            | "column_count"
            | "open"
            | "default_open"
            | "overlay_closable"
            | "anchor"
            | "frame_budget"
            | "mouse_button"
            | "open_delay"
            | "close_delay"
            | "transition"
            | "spring"
            | "frames"
            | "spin"
            | "loop" => {
                let bridged = args.values(method)?;
                let name = match method {
                    "disabled" => "disabled",
                    "selectable" => "selectable",
                    "highlight_range" => "highlight_range",
                    "scrollable" => "scrollable",
                    "raw_html" => "raw_html",
                    "selected" => "selected",
                    "checked" => "checked",
                    "tooltip" => "tooltip",
                    "role" => "role",
                    "aria_selected" => "aria_selected",
                    "aria_active_descendant" => "aria_active_descendant",
                    "track_focus" => "track_focus",
                    "track_scroll" => "track_scroll",
                    "with_item_to_measure_index" => "with_item_to_measure_index",
                    "content_focus_handle" => "content_focus_handle",
                    "key_context" => "key_context",
                    "aria_level" => "aria_level",
                    "keep_mounted" => "keep_mounted",
                    "tab_index" => "tab_index",
                    "tab_stop" => "tab_stop",
                    "id" => "id",
                    "overflow_scroll" => "overflow_scroll",
                    "overflow_x_scroll" => "overflow_x_scroll",
                    "overflow_y_scroll" => "overflow_y_scroll",
                    "overflow_scrollbar" => "overflow_scrollbar",
                    "overflow_x_scrollbar" => "overflow_x_scrollbar",
                    "overflow_y_scrollbar" => "overflow_y_scrollbar",
                    "mode" => "mode",
                    "scroll_size" => "scroll_size",
                    "viewport_from_layout" => "viewport_from_layout",
                    "controls_right" => "controls_right",
                    "panel_visible" => "panel_visible",
                    "panel_size" => "panel_size",
                    "size_range" => "size_range",
                    "set_position" => "set_position",
                    "pressed" => "pressed",
                    "start" => "start",
                    "value" => "value",
                    "indeterminate" => "indeterminate",
                    "axis" => "axis",
                    "row_count" => "row_count",
                    "column_count" => "column_count",
                    "open" => "open",
                    "default_open" => "default_open",
                    "overlay_closable" => "overlay_closable",
                    "anchor" => "anchor",
                    "frame_budget" => "frame_budget",
                    "mouse_button" => "mouse_button",
                    "open_delay" => "open_delay",
                    "close_delay" => "close_delay",
                    "transition" => "transition",
                    "spring" => "spring",
                    "frames" => "frames",
                    "spin" => "spin",
                    "loop" => "loop",
                    "href" => "href",
                    "drag_paths" => "drag_paths",
                    _ => "accessibility_label",
                };
                if name == "id"
                    && bridged
                        .first()
                        .and_then(|value| value.as_str().ok())
                        .is_none()
                {
                    return Err(Exception::throw_type(
                        ctx,
                        "id(name) expects a string; it is the element's stable identity, so it \
                         must not change between renders",
                    ));
                }
                // Dropping a non-string here would leave an element that
                // looks tooltipped and shows nothing on hover. It is also the
                // one place to say that the element form is not bound yet.
                if name == "tooltip"
                    && bridged
                        .first()
                        .and_then(|value| value.as_str().ok())
                        .is_none()
                {
                    return Err(Exception::throw_type(
                        ctx,
                        "tooltip(text) expects a string; a tooltip built from an element is not \
                         bound yet",
                    ));
                }
                // A bar that silently sits at zero because the percentage
                // arrived as a string is the kind of bug that gets blamed on
                // the layout. Say it at the call site instead.
                if name == "value" && bridged.first().and_then(finite_number).is_none() {
                    return Err(Exception::throw_type(
                        ctx,
                        "value(percent) expects a number between 0 and 100",
                    ));
                }
                if name == "set_position" {
                    let position = bridged.first().and_then(finite_whole_number);
                    let size = bridged.get(1).and_then(finite_whole_number);
                    if !matches!((position, size), (Some(position), Some(size)) if position >= 1.0 && size >= position && size <= usize::MAX as f32)
                    {
                        return Err(Exception::throw_type(
                            ctx,
                            "set_position(position, size) expects whole finite numbers with 1 <= position <= size",
                        ));
                    }
                }
                if name == "size_range" {
                    let Some(min) = bridged.first().and_then(finite_number) else {
                        return Err(Exception::throw_range(
                            ctx,
                            "size_range minimum does not fit the native pixel range",
                        ));
                    };
                    let max = match bridged.get(1) {
                        Some(value) => Some(finite_number(value).ok_or_else(|| {
                            Exception::throw_range(
                                ctx,
                                "size_range maximum does not fit the native pixel range",
                            )
                        })?),
                        None => None,
                    };
                    if max.is_some_and(|max| max < min) {
                        return Err(Exception::throw_range(
                            ctx,
                            "size_range maximum must be greater than or equal to its minimum",
                        ));
                    }
                }
                if matches!(name, "row_count" | "column_count")
                    && !bridged
                        .first()
                        .and_then(finite_whole_number)
                        .is_some_and(|count| count >= 0.0 && count <= usize::MAX as f32)
                {
                    return Err(Exception::throw_type(
                        ctx,
                        &format!("{name}(count) expects a non-negative whole finite number"),
                    ));
                }
                // An unknown role is silence in the accessibility tree, and
                // silence is exactly what `role` was called to prevent. The
                // one filtered variant is named separately, because "unknown
                // role" is not the answer to a script that asked for it.
                if name == "role" {
                    let Some(named) = bridged.first().and_then(|value| value.as_str().ok()) else {
                        return Err(Exception::throw_type(
                            ctx,
                            "role(name) expects a string; see the Role type in gpui-kit.d.ts",
                        ));
                    };
                    if named == crate::materialize::a11y::FILTERED_ROLE {
                        return Err(Exception::throw_type(
                            ctx,
                            "role(\"generic_container\") announces nothing: GPUI filters that \
                             role out of the accessibility tree. Leave the role off instead, \
                             or name the role the element really has",
                        ));
                    }
                    if crate::materialize::a11y::role_from_name(named).is_none() {
                        return Err(Exception::throw_type(
                            ctx,
                            &format!(
                                "unknown accessibility role `{named}`; the names mirror \
                                 gpui::Role in snake_case — see the Role type in gpui-kit.d.ts"
                            ),
                        ));
                    }
                }
                // A tab index of 1.5 is not a position in the tab order; it is
                // a number the script computed wrongly, and rounding it here
                // would put the control somewhere nobody chose.
                if name == "tab_index"
                    && !bridged
                        .first()
                        .and_then(|value| value.as_f32().ok())
                        .is_some_and(|index| index.fract() == 0.0)
                {
                    return Err(Exception::throw_type(
                        ctx,
                        "tab_index(index) expects a whole number",
                    ));
                }
                if name == "href" {
                    let Some(target) = bridged.first().and_then(|value| value.as_str().ok()) else {
                        return Err(Exception::throw_type(ctx, "href(url) expects a string"));
                    };
                    if !is_openable_url(target) {
                        return Err(Exception::throw_type(
                            ctx,
                            "href(url) expects an absolute HTTP(S) URL with a host",
                        ));
                    }
                }
                self.push_op_checked(ctx, self.push_op(id, SpecOp::Method(name, bridged)))
            }
            // A dock command carries no script value: it names a container in
            // the area and what to ask it. That is why a tab can report its
            // click at all — a chrome handler runs once per frame for as long
            // as the dock is on screen, so a callback registered inside one
            // would pile up the way a virtual list's row handlers would.
            "select_tab" | "close_panel" | "toggle_zoom" | "drag_tab" | "drop_tab"
            | "toggle_dock" | "resize_dock" => {
                let bridged = args.values(method)?;
                let name = match method {
                    "select_tab" => "select_tab",
                    "close_panel" => "close_panel",
                    "toggle_zoom" => "toggle_zoom",
                    "drag_tab" => "drag_tab",
                    "drop_tab" => "drop_tab",
                    "toggle_dock" => "toggle_dock",
                    _ => "resize_dock",
                };
                if !bridged
                    .first()
                    .and_then(|value| value.as_f32().ok())
                    .is_some_and(|handle| handle >= 0.0)
                {
                    return Err(Exception::throw_type(
                        ctx,
                        &format!(
                            "{name}(...) expects the group or dock its chrome handler was given as its first argument"
                        ),
                    ));
                }
                self.push_op_checked(ctx, self.push_op(id, SpecOp::Method(name, bridged)))
            }
            "move_to" | "line_to" | "curve_to" | "cubic_bezier_to" | "arc_to" | "close"
            | "dash_array" => {
                let bridged = args.values(method)?;
                let name = match method {
                    "move_to" => "move_to",
                    "line_to" => "line_to",
                    "curve_to" => "curve_to",
                    "cubic_bezier_to" => "cubic_bezier_to",
                    "arc_to" => "arc_to",
                    "close" => "close",
                    _ => "dash_array",
                };
                self.push_op_checked(ctx, self.push_op(id, SpecOp::Method(name, bridged)))
            }
            _ => {
                if let Some(index) = style::nullary_index(method) {
                    return self
                        .push_op_checked(ctx, self.push_op(id, SpecOp::NullaryStyle(index)));
                }
                if let Some(name) = style::param_style_name(method) {
                    let bridged = args.values(name)?;
                    // Validate eagerly so a bad argument reports at the call
                    // site instead of surfacing during materialize.
                    style::apply_param(name, &bridged, Default::default())
                        .map_err(|error| Exception::throw_type(ctx, error.message()))?;
                    return self
                        .push_op_checked(ctx, self.push_op(id, SpecOp::ParamStyle(name, bridged)));
                }
                Err(Exception::throw_type(ctx, &unknown_method(method)))
            }
        }
    }
}
