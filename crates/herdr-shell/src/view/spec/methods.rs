//! Decode method names once. Each native consumer matches its own set exhaustively.
use std::fmt;

macro_rules! methods {
    ($($kind:ident { $($item:ident => $name:literal,)+ })+) => {
        #[derive(Clone, Copy)]
        pub(crate) enum BuilderMethod { $( $kind($kind), )+ }

        impl BuilderMethod {
            pub(crate) const ALL: &[(&str, Self)] = &[
                $( $( ($name, Self::$kind($kind::$item)), )+ )+
            ];

            pub(crate) fn parse(name: &str) -> Option<Self> {
                match name {
                    $( $( $name => Some(Self::$kind($kind::$item)), )+ )+
                    _ => None,
                }
            }
        }

        $(
            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            pub(crate) enum $kind { $( $item, )+ }

            impl fmt::Display for $kind {
                fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
                    out.write_str(match self { $( Self::$item => $name, )+ })
                }
            }
        )+
    };
}

methods! {
    Event {
        Click => "on_click",
        LinkClick => "on_link_click",
        SelectionChange => "on_selection_change",
        MouseMove => "on_mouse_move",
        WindowMouseMove => "on_window_mouse_move",
        Hover => "on_hover",
        KeyDown => "on_key_down",
        KeyUp => "on_key_up",
        ModifiersChanged => "on_modifiers_changed",
        MouseDownOut => "on_mouse_down_out",
        Drop => "on_drop",
        ScrollWheel => "on_scroll_wheel",
        Pinch => "on_pinch",
        ItemClick => "on_item_click",
        ItemSecondaryClick => "on_item_secondary_click",
        Resize => "on_resize",
        SizeChange => "on_size_change",
        Change => "on_change",
        Token => "token",
        TokenClick => "on_token_click",
        TokenHover => "on_token_hover",
        Confirm => "on_confirm",
        Dismiss => "on_dismiss",
        Step => "on_step",
        OpenChange => "on_open_change",
    }
    MouseEvent {
        Down => "on_mouse_down",
        Up => "on_mouse_up",
        WindowUp => "on_window_mouse_up",
    }
    ChromeHook {
        TabBar => "tab_bar",
        EmptyGroup => "empty_group",
        DropIndicator => "drop_indicator",
        Dock => "dock",
    }
    Property {
        Disabled => "disabled",
        Selectable => "selectable",
        HighlightRange => "highlight_range",
        Scrollable => "scrollable",
        RawHtml => "raw_html",
        MarkdownImages => "markdown_images",
        Selected => "selected",
        Checked => "checked",
        AccessibilityLabel => "accessibility_label",
        Tooltip => "tooltip",
        Role => "role",
        AriaSelected => "aria_selected",
        AriaActiveDescendant => "aria_active_descendant",
        TrackFocus => "track_focus",
        TrackScroll => "track_scroll",
        WithItemToMeasureIndex => "with_item_to_measure_index",
        ContentFocusHandle => "content_focus_handle",
        KeyContext => "key_context",
        AriaLevel => "aria_level",
        KeepMounted => "keep_mounted",
        TabIndex => "tab_index",
        TabStop => "tab_stop",
        Href => "href",
        DragPaths => "drag_paths",
        Id => "id",
        OverflowScroll => "overflow_scroll",
        OverflowXScroll => "overflow_x_scroll",
        OverflowYScroll => "overflow_y_scroll",
        OverflowScrollbar => "overflow_scrollbar",
        OverflowXScrollbar => "overflow_x_scrollbar",
        OverflowYScrollbar => "overflow_y_scrollbar",
        Mode => "mode",
        ScrollSize => "scroll_size",
        ViewportFromLayout => "viewport_from_layout",
        ControlsRight => "controls_right",
        PanelVisible => "panel_visible",
        PanelSize => "panel_size",
        SizeRange => "size_range",
        SetPosition => "set_position",
        Pressed => "pressed",
        Start => "start",
        Value => "value",
        Indeterminate => "indeterminate",
        Axis => "axis",
        RowCount => "row_count",
        ColumnCount => "column_count",
        Open => "open",
        DefaultOpen => "default_open",
        OverlayClosable => "overlay_closable",
        Anchor => "anchor",
        FrameBudget => "frame_budget",
        MouseButton => "mouse_button",
        OpenDelay => "open_delay",
        CloseDelay => "close_delay",
    }
    Slot {
        Content => "content",
        Trigger => "trigger",
        Input => "input",
        DecrementButton => "decrement_button",
        IncrementButton => "increment_button",
        Image => "image",
        Fallback => "fallback",
        Header => "header",
        Footer => "footer",
        Panel => "panel",
    }
    StateStyle {
        Hover => "hover",
        Active => "active",
        Focus => "focus",
        RangeStyle => "range_style",
        CellStyle => "cell_style",
        CellActiveStyle => "cell_active_style",
        CaretStyle => "caret_style",
    }
    MotionMethod {
        Transition => "transition",
        Spring => "spring",
        Frames => "frames",
        Spin => "spin",
        Loop => "loop",
    }
    PathMethod {
        MoveTo => "move_to",
        LineTo => "line_to",
        CurveTo => "curve_to",
        CubicBezierTo => "cubic_bezier_to",
        ArcTo => "arc_to",
        Close => "close",
        DashArray => "dash_array",
    }
    DockMethod {
        SelectTab => "select_tab",
        ClosePanel => "close_panel",
        ToggleZoom => "toggle_zoom",
        DragTab => "drag_tab",
        DropTab => "drop_tab",
        ToggleDock => "toggle_dock",
        ResizeDock => "resize_dock",
    }
}
