//! Layout documents describe a tree of blocks, rows, columns and stacks.

mod appearance;
mod edit;
mod floating;
mod options;
mod traversal;

pub use appearance::{
    Background, Corners, Divider, Fit, FocusLook, Header, HeaderContent, Line, Look, Padding,
    PaneFrame, SelectionOutline, Titlebar,
};
pub use floating::{Align, Edge, Float, snap};
pub use options::Projection;

use options::{LayoutOptions, read_options};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What a block shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Content {
    Terminal {
        terminal: String,
    },
    Mod {
        #[serde(rename = "mod")]
        name: String,
        #[serde(default, skip_serializing_if = "Value::is_null")]
        props: Value,
    },
    /// A tab's terminals as it arranges them (`"active"`: the selected one),
    /// each pane wrapped as `pane` says.
    Tab {
        #[serde(alias = "context")]
        tab: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pane: Option<Box<PaneFrame>>,
    },
    /// An agent's terminal, full size (`"focused"`: the selected agent).
    Agent {
        agent: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Size {
    Px { px: f32 },
    Weight { weight: f32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Kind {
    Block {
        content: Content,
    },
    Row {
        children: Vec<Node>,
    },
    Column {
        children: Vec<Node>,
    },
    Stack {
        children: Vec<Node>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        header: Option<Header>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(remote = "Self")]
pub struct Node {
    #[serde(default)]
    pub id: String,
    #[serde(
        default,
        deserialize_with = "read_options",
        skip_serializing_if = "Option::is_none"
    )]
    options: Option<LayoutOptions>,
    #[serde(flatten)]
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// A name for people: tab captions use it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Background>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Line>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corners: Option<Corners>,
    /// `sm`, `md` or `lg`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<Padding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<FocusLook>,
    /// Theme, fonts, terminal look for everything inside (cascading).
    #[serde(flatten)]
    pub look: Look,
    /// row/column: space between children.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<f32>,
    /// row/column: one line between children.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub divider: Option<Divider>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub movable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resizable: Option<bool>,
    /// Blocks floating over this node.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub floating: Vec<Float>,
    /// Root only: `"system"` (default) or `"none"` (the layout draws its own).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub titlebar: Option<Titlebar>,
    /// Root only, macOS with `"titlebar": "none"`: where the window buttons sit, px `[x, y]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traffic_lights: Option<[f32; 2]>,
    /// Root only: a picture of the layout for the settings screen (svg or png,
    /// relative to the app's folder: `layouts/<name>.svg`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    /// Root only: the terminal right-click menu's mod (default: `menu`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_menu: Option<String>,
    /// Root only: mods that can handle a terminal link, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub link_handlers: Vec<String>,
    /// Root only: the mod that shows notifications (default: `toast`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toast: Option<String>,
    /// Dragging this node moves the window; a double-click maximizes it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub window_drag: bool,
    /// Root only: blur what's behind the window where the system can, so
    /// colors with alpha show the desktop through frosted glass.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub window_blur: bool,
}

impl Serialize for Node {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Node::serialize(self, serializer)
    }
}

impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let node = Node::deserialize(deserializer)?;
        if node.corners.is_some() && matches!(node.kind, Kind::Block { .. }) {
            return Err(serde::de::Error::custom(
                "corners require a row, column or stack",
            ));
        }
        if node.children().iter().any(|child| child.options.is_some()) {
            return Err(serde::de::Error::custom(
                "options are only allowed on the root layout node",
            ));
        }
        node.validate_option_sets()
            .map_err(serde::de::Error::custom)?;
        Ok(node)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Row,
    Column,
}

impl Node {
    pub fn new(id: impl Into<String>, kind: Kind) -> Node {
        Node {
            id: id.into(),
            options: None,
            kind,
            size: None,
            min: None,
            max: None,
            hidden: false,
            title: None,
            background: None,
            border: None,
            radius: None,
            corners: None,
            shadow: None,
            padding: None,
            focus: None,
            look: Look::default(),
            gap: None,
            divider: None,
            movable: None,
            closable: None,
            resizable: None,
            floating: Vec::new(),
            titlebar: None,
            traffic_lights: None,
            preview: None,
            terminal_menu: None,
            link_handlers: Vec::new(),
            toast: None,
            window_drag: false,
            window_blur: false,
        }
    }

    pub fn block(id: impl Into<String>, content: Content) -> Node {
        Node::new(id, Kind::Block { content })
    }

    pub fn container(id: impl Into<String>, axis: Axis, children: Vec<Node>) -> Node {
        Node::new(
            id,
            match axis {
                Axis::Row => Kind::Row { children },
                Axis::Column => Kind::Column { children },
            },
        )
    }

    pub fn children(&self) -> &[Node] {
        match &self.kind {
            Kind::Row { children } | Kind::Column { children } | Kind::Stack { children, .. } => {
                children
            }
            Kind::Block { .. } => &[],
        }
    }

    pub fn children_mut(&mut self) -> Option<&mut Vec<Node>> {
        match &mut self.kind {
            Kind::Row { children } | Kind::Column { children } | Kind::Stack { children, .. } => {
                Some(children)
            }
            Kind::Block { .. } => None,
        }
    }

    /// Unsized siblings receive one share of the space left by fixed panes.
    pub fn split_size(&self) -> Size {
        self.size.unwrap_or(Size::Weight { weight: 1.0 })
    }

    pub fn axis(&self) -> Option<Axis> {
        match self.kind {
            Kind::Row { .. } => Some(Axis::Row),
            Kind::Column { .. } => Some(Axis::Column),
            _ => None,
        }
    }

    pub fn content(&self) -> Option<&Content> {
        match &self.kind {
            Kind::Block { content } => Some(content),
            _ => None,
        }
    }

    pub fn tab_frame(&self) -> Option<&PaneFrame> {
        match self.content()? {
            Content::Tab { pane, .. } => pane.as_deref(),
            _ => None,
        }
    }

    pub fn terminal(&self) -> Option<&str> {
        match self.content() {
            Some(Content::Terminal { terminal }) => Some(terminal),
            _ => None,
        }
    }

    /// A pane in a tab: a terminal, or a mod beside them (a viewer, a board).
    pub fn is_pane(&self) -> bool {
        matches!(
            self.content(),
            Some(Content::Terminal { .. } | Content::Mod { .. })
        )
    }

    pub fn closable(&self) -> bool {
        self.closable.unwrap_or(true)
    }

    pub fn resizable(&self) -> bool {
        self.resizable.unwrap_or(true)
    }
}
