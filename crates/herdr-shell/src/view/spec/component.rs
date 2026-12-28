use super::CallbackId;
use crate::HostValue;
use gpui::SharedString;
use std::rc::Rc;

/// Retained description of GPUI's reusable `Background` value.
#[derive(Clone)]
pub(crate) struct BackgroundSpec {
    pub kind: BackgroundKind,
    pub opacity: f32,
}

#[derive(Clone)]
pub(crate) enum BackgroundKind {
    Solid {
        color: String,
    },
    LinearGradient {
        angle: f32,
        from: (String, f32),
        to: (String, f32),
        color_space: String,
    },
    PatternSlash {
        color: String,
        width: f32,
        interval: f32,
    },
    Checkerboard {
        color: String,
        size: f32,
    },
}

#[derive(Clone)]
pub(crate) struct ModuleComponentSpec {
    pub(crate) module: SharedString,
    pub(crate) component: SharedString,
    pub(crate) id: SharedString,
    pub(crate) props: HostValue,
    pub(crate) policy: Rc<crate::host::policy::Policy>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextViewFormat {
    Html,
    Markdown,
}

/// A document keeps the authority of the script that described it. Image
/// loads happen in later native rendering phases, after the script scope ends.
#[derive(Clone)]
pub(crate) struct TextViewSpec {
    pub(crate) id: SharedString,
    pub(crate) text: SharedString,
    pub(crate) format: TextViewFormat,
    pub(crate) policy: Rc<crate::host::policy::Policy>,
}

/// Which constructor produced a node.
#[derive(Clone)]
pub(crate) enum Component {
    Div,
    HFlex,
    VFlex,
    Module(ModuleComponentSpec),
    TextView(TextViewSpec),
    ChildView(ChildViewSpec),
    Text(String),
    Button(String),
    Link(String, Rc<crate::host::policy::Policy>),
    Checkbox(String),
    Switch(String),
    Scrollbar(String),
    Input(crate::runtime::entities::EntityHandle),
    Textarea(crate::runtime::entities::EntityHandle),
    Editor(crate::runtime::entities::EntityHandle),

    NumberInput(crate::runtime::entities::EntityHandle),
    OtpInput(crate::runtime::entities::EntityHandle),
    Svg(String),
    Accordion(String),
    AccordionItem,
    AccordionHeader,
    AccordionPanel,
    AccordionTrigger(String),
    Pagination(String),
    Avatar,
    AvatarImage(String),
    AvatarFallback,
    Image(String),
    Path {
        fill: bool,
        background: BackgroundSpec,
        stroke_width: f32,
    },
    Tabs(String),
    Tab(String),
    Progress(String),
    ProgressTrack,
    ProgressIndicator,
    FpsMonitor,
    Slider(crate::runtime::entities::EntityHandle),
    SliderTrack(crate::runtime::entities::EntityHandle),
    SliderIndicator(crate::runtime::entities::EntityHandle),
    SliderThumb(crate::runtime::entities::EntityHandle),
    Radio(String),
    Toggle(String),
    RadioGroup(String),
    ToggleGroup(String),
    Table(String),
    TableHeader(String),
    TableBody(String),
    TableRow(String, usize),
    TableHead(String, usize),
    TableCell(String, usize),
    TableCaption(String),
    Resizable(String, gpui::Axis),
    ResizablePanel,
    Collapsible,
    Popover(String),
    HoverCard(String),
    Popup(String),
    Select(String),
    Combobox(String),
    DatePicker(String, crate::runtime::entities::EntityHandle),
    DockArea(crate::runtime::entities::EntityHandle),
    // Placeholder for GPUI's already built element inside the script chrome.
    DockContent,
    // Row descriptions are requested during layout.
    List(Rc<ListSpec>),
}

/// Snapshots keep a child entity alive even after its script handle is released.
#[derive(Clone)]
pub(crate) struct ChildViewSpec {
    handle: crate::runtime::entities::EntityHandle,
    view: gpui::Entity<crate::view::ScriptView>,
}

impl ChildViewSpec {
    pub(crate) fn new(
        handle: crate::runtime::entities::EntityHandle,
        view: gpui::Entity<crate::view::ScriptView>,
    ) -> Self {
        Self { handle, view }
    }

    pub(crate) fn handle(&self) -> crate::runtime::entities::EntityHandle {
        self.handle
    }

    pub(crate) fn view(&self) -> &gpui::Entity<crate::view::ScriptView> {
        &self.view
    }
}

#[derive(Clone)]
pub(crate) struct ListSpec {
    pub id: SharedString,
    pub layout: ListLayout,
    pub get_key: CallbackId,
    pub render_items: CallbackId,
}

#[derive(Clone)]
pub(crate) enum ListLayout {
    Measured(usize),
    Uniform(usize),
    Virtual {
        axis: gpui::Axis,
        sizes: Rc<Vec<gpui::Size<gpui::Pixels>>>,
    },
}

impl ListLayout {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Measured(_) => "list",
            Self::Uniform(_) => "uniform_list",
            Self::Virtual {
                axis: gpui::Axis::Vertical,
                ..
            } => "v_virtual_list",
            Self::Virtual {
                axis: gpui::Axis::Horizontal,
                ..
            } => "h_virtual_list",
        }
    }

    pub(super) fn item_count(&self) -> usize {
        match self {
            Self::Measured(count) | Self::Uniform(count) => *count,
            Self::Virtual { sizes, .. } => sizes.len(),
        }
    }
}

impl Component {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Component::Div => "div",
            Component::HFlex => "h_flex",
            Component::VFlex => "v_flex",
            Component::Module(_) => "module_component",
            Component::TextView(_) => "TextView",
            Component::ChildView(_) => "child_view",
            Component::Text(_) => "text",
            Component::Button(_) => "Button",
            Component::Link(..) => "Link",
            Component::Checkbox(_) => "Checkbox",
            Component::Switch(_) => "Switch",
            Component::Scrollbar(_) => "Scrollbar",
            Component::Input(_) => "Input",
            Component::Textarea(_) => "Textarea",
            // HERDR: source editor in spec diagnostics.
            Component::Editor(_) => "Editor",
            Component::NumberInput(_) => "NumberInput",
            Component::OtpInput(_) => "OtpInput",
            Component::Svg(_) => "svg",
            Component::Image(_) => "image",
            Component::Accordion(_) => "Accordion",
            Component::AccordionItem => "AccordionItem",
            Component::AccordionHeader => "AccordionHeader",
            Component::AccordionPanel => "AccordionPanel",
            Component::AccordionTrigger(_) => "AccordionTrigger",
            Component::Pagination(_) => "Pagination",
            Component::Avatar => "Avatar",
            Component::AvatarImage(_) => "AvatarImage",
            Component::AvatarFallback => "AvatarFallback",
            Component::Path { fill: true, .. } => "path fill",
            Component::Path { fill: false, .. } => "path stroke",
            Component::Tabs(_) => "Tabs",
            Component::Tab(_) => "Tab",
            Component::Progress(_) => "Progress",
            Component::ProgressTrack => "ProgressTrack",
            Component::ProgressIndicator => "ProgressIndicator",
            Component::FpsMonitor => "FpsMonitor",
            Component::Slider(_) => "Slider",
            Component::SliderTrack(_) => "SliderTrack",
            Component::SliderIndicator(_) => "SliderIndicator",
            Component::SliderThumb(_) => "SliderThumb",
            Component::Radio(_) => "Radio",
            Component::Toggle(_) => "Toggle",
            Component::RadioGroup(_) => "RadioGroup",
            Component::ToggleGroup(_) => "ToggleGroup",
            Component::Table(_) => "Table",
            Component::TableHeader(_) => "TableHeader",
            Component::TableBody(_) => "TableBody",
            Component::TableRow(..) => "TableRow",
            Component::TableHead(..) => "TableHead",
            Component::TableCell(..) => "TableCell",
            Component::TableCaption(_) => "TableCaption",
            Component::DockArea(_) => "dock_area",
            Component::DockContent => "dock_content",
            // Named after the constructor rather than the type, because the
            // axis is not a call a reader of the dump could otherwise see.
            Component::Resizable(_, gpui::Axis::Horizontal) => "h_resizable",
            Component::Resizable(_, gpui::Axis::Vertical) => "v_resizable",
            Component::ResizablePanel => "resizable_panel",
            Component::Collapsible => "Collapsible",
            Component::Popover(_) => "Popover",
            Component::HoverCard(_) => "HoverCard",
            Component::Popup(_) => "Popup",
            Component::Select(_) => "Select",
            Component::Combobox(_) => "Combobox",
            Component::DatePicker(..) => "DatePicker",
            Component::List(spec) => spec.layout.name(),
        }
    }
}
