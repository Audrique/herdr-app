//! Export lists consumed by the module loader and the declarations.

/// GPUI's own elements and this runtime's script surface.
pub(crate) const GPUI: &[&str] = &[
    // Views (`ScriptView`).
    "View",
    // Elements GPUI itself draws.
    "div",
    "svg",
    "image",
    // GPUI's own lazy lists. Base's virtual lists live in `gpui-base`;
    // these are GPUI's, and are exported where `div` is.
    "list",
    "uniform_list",
    "PathBuilder",
    "Background",
];

/// Components, layout helpers and the theme, all owned by `gpui-base`.
pub(crate) const GPUI_BASE: &[&str] = &[
    // Layout.
    "h_flex",
    "v_flex",
    // Controls.
    "Button",
    "Link",
    "Checkbox",
    "Switch",
    "Tabs",
    "Tab",
    "Progress",
    "ProgressTrack",
    "ProgressIndicator",
    "Avatar",
    "AvatarImage",
    "AvatarFallback",
    "Pagination",
    "pagination_items",
    "CalendarState",
    "Accordion",
    "AccordionItem",
    "AccordionHeader",
    "AccordionPanel",
    "AccordionTrigger",
    "Radio",
    "Toggle",
    "RadioGroup",
    "ToggleGroup",
    "Table",
    "TableHeader",
    "TableBody",
    "TableRow",
    "TableHead",
    "TableCell",
    "TableCaption",
    "h_resizable",
    "v_resizable",
    "resizable_panel",
    "Collapsible",
    "Popover",
    "HoverCard",
    "Popup",
    "Select",
    "Combobox",
    "DatePicker",
    "Scrollbar",
    "v_virtual_list",
    "h_virtual_list",
    "VirtualListScrollHandle",
    "ScrollHandle",
    // Text editing.
    "Input",
    "InputState",
    "NumberInput",
    // HERDR: source editor exports in gpui-base.
    "Editor",
    "EditorState",
    "Textarea",
    "TextView",
    "TextareaState",
    "SliderState",
    "Slider",
    "SliderTrack",
    "SliderIndicator",
    "SliderThumb",
    "OtpState",
    "OtpInput",
    // Dock. The area is the state and `dock_area` is one description of
    // it, which is the split `v_virtual_list` already has.
    "DockArea",
    "dock_area",
    "dock_content",
    // Theme (`theme_api`). The theme belongs to `gpui-base`, even though
    // mutation is legal only while a host call supplies the current App.
    "set_theme",
];

/// The performance overlay, owned by `gpui-fps`: the element form, and
/// the root-owned HUD a script switches on and off.
pub(crate) const GPUI_FPS: &[&str] = &[
    "fps_monitor",
    "show_fps_monitor",
    "hide_fps_monitor",
    "fps_monitor_visible",
];

/// Shell-owned shared types. Module components are exported from their
/// host modules rather than through a public generic dispatcher.
pub(crate) const GPUI_SHELL: &[&str] = &[];
