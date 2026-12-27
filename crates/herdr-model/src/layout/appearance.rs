use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    #[serde(default = "one")]
    pub width: f32,
    #[serde(default = "border_token")]
    pub color: String,
}

/// `hover` shows while the pointer is over a resizable edge, `active` while dragging it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Divider {
    #[serde(default = "one")]
    pub width: f32,
    #[serde(default = "border_token")]
    pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hover: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<String>,
}

impl Divider {
    pub fn color_for(&self, hovered: bool, dragging: bool) -> &str {
        let active = if dragging {
            self.active.as_ref().or(self.hover.as_ref())
        } else {
            None
        };
        let hover = if hovered { self.hover.as_ref() } else { None };
        active.or(hover).unwrap_or(&self.color)
    }
}

fn one() -> f32 {
    1.0
}

fn border_token() -> String {
    "border".into()
}

/// What a node is painted with: a color (theme name or `#rrggbb[aa]`), a
/// two-color gradient at an angle, or an image from the app's home folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Background {
    Color(String),
    Gradient {
        gradient: [String; 2],
        /// Degrees, CSS-style: 180 runs top to bottom.
        #[serde(default = "down")]
        angle: f32,
    },
    Image {
        image: String,
        #[serde(default)]
        fit: Fit,
    },
}

fn down() -> f32 {
    180.0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    #[default]
    Cover,
    Contain,
}

/// Space inside a node's edge, px: one number, or `[vertical, horizontal]`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Padding {
    All(f32),
    Axes([f32; 2]),
}

impl Padding {
    /// (vertical, horizontal)
    pub fn axes(self) -> (f32, f32) {
        match self {
            Padding::All(v) => (v, v),
            Padding::Axes([y, x]) => (y, x),
        }
    }
}

/// Layout look cascades down the tree: the nearest node setting a field wins.
/// Unset root fields fall back to settings.json.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Look {
    /// The terminals' font and size (px at zoom 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    /// The terminals' text weight, 100 to 900.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<u16>,
    /// The terminals' bold text weight, 100 to 900.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_weight_bold: Option<u16>,
    /// Cell height multiplier, 0.8..2 (1 keeps the font's natural rows).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_line_height: Option<f32>,
    /// Cell width multiplier, 0.8..2 (1 keeps the font's natural columns).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_cell_width: Option<f32>,
    /// Wheel and trackpad scroll multiplier, 0.1..5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_scroll_speed: Option<f32>,
    /// The mods' font.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_font: Option<String>,
    /// Space between a terminal's edge and its text, px: [x, y].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_padding: Option<[f32; 2]>,
    /// 0..1: below 1, what's behind a terminal shows through its background.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_opacity: Option<f32>,
}

/// How a focused node (one containing the focused block) looks instead.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FocusLook {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Line>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HeaderContent {
    /// `"tabs"`: Herdr's plain built-in tab strip (fallback).
    Builtin(String),
    Mod {
        #[serde(rename = "mod")]
        name: String,
        #[serde(default, skip_serializing_if = "Value::is_null")]
        props: Value,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub content: HeaderContent,
    /// `always` (default) or `hover`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reveal: Option<String>,
    /// Height in px (default 30).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    /// `top` (default) or `bottom`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<String>,
    /// Paint the program's background under the header when one is resolved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub program_background: bool,
}

impl Header {
    pub fn hover(&self) -> bool {
        self.reveal.as_deref() == Some("hover")
    }

    pub fn bottom(&self) -> bool {
        self.position.as_deref() == Some("bottom")
    }
}

/// Paints a framed terminal's resting border in the selected mode's color.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SelectionOutline {
    #[serde(rename = "type")]
    pub type_color: String,
    #[serde(rename = "whistle")]
    pub whistle_color: String,
    #[serde(rename = "resize", default, skip_serializing_if = "Option::is_none")]
    pub resize_color: Option<String>,
    /// A visible Whistle block in this layout, not a keyboard focus target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whistle_anchor: Option<String>,
}

/// How a layout wraps each pane of the tab it shows: a look, and a
/// header mod per pane (told its `pane` and `terminal` in props).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PaneFrame {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<Header>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Background>,
    /// `sm`, `md` or `lg`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Line>,
    /// The border while the pane has focus.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<Line>,
    /// Whether to draw the focus line when the tab has one pane or is zoomed (default: true).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_lone: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_outline: Option<SelectionOutline>,
    /// How much a pane fades while another pane of its tab is selected, 0 to
    /// 1: the terminal's background colour painted over it at that opacity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub veil: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f32>,
    /// Rounded edges over the square frame, against the tab block's background.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corners: Option<Corners>,
    /// Space between panes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<f32>,
    /// Frame a tab's only pane too (default: only when it's split).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lone: bool,
}

/// Who draws the window's title bar (the root node says).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Titlebar {
    /// The system's (on macOS, an empty strip the window buttons sit in).
    #[default]
    System,
    /// None: the layout draws its own, with `window_drag` nodes.
    #[serde(rename = "none")]
    Layout,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Corners {
    #[serde(deserialize_with = "corner_radii")]
    pub radii: [f32; 4],
    pub outside: String,
}

fn corner_radii<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<[f32; 4], D::Error> {
    let radii = <[f32; 4]>::deserialize(deserializer)?;
    if radii.iter().any(|r| !r.is_finite() || *r < 0.0) {
        return Err(serde::de::Error::custom(
            "corner radii must be finite and nonnegative",
        ));
    }
    Ok(radii)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Content, Kind, Node, Size};

    #[test]
    fn nodes_carry_looks_backgrounds_padding_and_shadows() {
        let json = r##"{ "id": "root", "type": "column", "theme": "ink", "font": "Berkeley Mono", "font_size": 13, "font_weight": 300, "font_weight_bold": 600,
      "terminal_opacity": 0.85, "padding": [16, 12], "shadow": "lg",
      "background": { "gradient": ["#123a6e", "#2a6db3"], "angle": 160 },
      "children": [ { "id": "a", "type": "block", "content": { "mod": "x" }, "background": "surface", "padding": 8 },
                    { "id": "b", "type": "block", "content": { "mod": "y" }, "background": { "image": "bg/sky.jpg" } } ] }"##;
        let n: Node = serde_json::from_str(json).unwrap();
        assert_eq!(
            (n.look.font_size, n.look.terminal_opacity),
            (Some(13.0), Some(0.85))
        );
        assert_eq!(
            (n.look.font_weight, n.look.font_weight_bold),
            (Some(300), Some(600))
        );
        assert_eq!(n.padding.map(Padding::axes), Some((16.0, 12.0)));
        assert!(matches!(n.background, Some(Background::Gradient { angle, .. }) if angle == 160.0));
        assert_eq!(
            n.find("a").unwrap().background,
            Some(Background::Color("surface".into()))
        );
        assert!(matches!(
            &n.find("b").unwrap().background,
            Some(Background::Image {
                fit: Fit::Cover,
                ..
            })
        ));
        let back: Node = serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap();
        assert_eq!(back, n);
    }

    #[test]
    fn layout_container_corners_round_trip() {
        let json = serde_json::json!({
            "id": "outer",
            "type": "row",
            "corners": { "radii": [11., 0., 5.25, 8.], "outside": "chrome" },
            "children": []
        });
        let node: Node = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(node).unwrap(), json);

        let mut invalid = json;
        invalid["corners"]["radii"][0] = serde_json::json!(-1);
        assert!(serde_json::from_value::<Node>(invalid).is_err());
        let block = serde_json::json!({
            "type": "block", "content": { "mod": "example" },
            "corners": { "radii": [11, 11, 11, 11], "outside": "chrome" }
        });
        let error = serde_json::from_value::<Node>(block).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("corners require a row, column or stack")
        );
        assert!(
            serde_json::to_value(Node::new("outer", Kind::Row { children: vec![] }))
                .unwrap()
                .get("corners")
                .is_none()
        );
    }

    #[test]
    fn tab_blocks_say_how_their_panes_are_framed() {
        let json = r#"{ "id": "main", "type": "block", "content": { "tab": "active",
      "pane": { "header": { "content": { "mod": "pane" }, "height": 28, "reveal": "hover", "position": "bottom" },
                "radius": 10, "gap": 8, "lone": true, "border": { "width": 1, "color": "border" }, "veil": 0.4 } } }"#;
        let n: Node = serde_json::from_str(json).unwrap();
        let Some(Content::Tab { pane: Some(f), .. }) = n.content() else {
            panic!("no frame")
        };
        let h = f.header.as_ref().unwrap();
        assert!(h.hover() && h.bottom() && f.lone);
        assert_eq!(
            (f.radius, f.gap, h.height),
            (Some(10.0), Some(8.0), Some(28.0))
        );
        assert_eq!(f.veil, Some(0.4));
        let back: Node = serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap();
        assert_eq!(back, n);
    }

    #[test]
    fn layout_pane_corners_round_trip() {
        let source = serde_json::json!({
            "type": "block", "background": "chrome",
            "content": {"tab": "active", "pane": {
                "gap": 6.0, "corners": {"radii": [11., 8., 0., 4.25], "outside": "chrome"}
            }}
        });
        let layout: Node = serde_json::from_value(source.clone()).unwrap();
        let serialized = serde_json::to_value(&layout).unwrap();
        assert_eq!(serialized["content"]["pane"], source["content"]["pane"]);
        let mut invalid = source;
        invalid["content"]["pane"]["corners"]["radii"][1] = serde_json::json!(-1);
        assert!(serde_json::from_value::<Node>(invalid).is_err());
        assert!(
            serde_json::to_value(PaneFrame::default())
                .unwrap()
                .get("corners")
                .is_none()
        );
    }

    #[test]
    fn documents_parse_with_types_sizes_and_looks() {
        let json = r#"{ "id": "root", "type": "row", "divider": {"width": 1, "color": "border"}, "window_blur": true,
      "children": [
        { "id": "sidebar", "type": "column", "size": {"px": 260},
          "children": [ { "id": "spaces", "type": "block", "content": {"mod": "spaces"} },
                        { "id": "agents", "type": "block", "content": {"mod": "agents"} } ] },
        { "id": "main", "type": "block", "content": {"tab": "active"} } ] }"#;
        let n: Node = serde_json::from_str(json).unwrap();
        assert_eq!(
            n.find("sidebar").unwrap().size,
            Some(Size::Px { px: 260.0 })
        );
        assert!(n.window_blur && !n.find("sidebar").unwrap().window_blur);
        assert_eq!(
            n.find("main").unwrap().content(),
            Some(&Content::Tab {
                tab: "active".into(),
                pane: None
            })
        );
        let back: Node = serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap();
        assert_eq!(back, n);
    }

    #[test]
    fn dividers_take_hover_and_active_colors_only_when_given() {
        let plain: Divider = serde_json::from_str(r#"{"width": 1, "color": "border"}"#).unwrap();
        assert_eq!(
            (plain.hover.as_deref(), plain.active.as_deref()),
            (None, None)
        );
        assert_eq!(
            serde_json::to_value(&plain).unwrap(),
            serde_json::json!({"width": 1.0, "color": "border"})
        );
        for (hovered, dragging) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(plain.color_for(hovered, dragging), "border");
        }
        let lit: Divider = serde_json::from_str(
            r##"{"color": "#00000000", "hover": "accent", "active": "#3b82f6"}"##,
        )
        .unwrap();
        assert_eq!(lit.width, 1.0);
        assert_eq!(lit.color_for(false, false), "#00000000");
        assert_eq!(lit.color_for(true, false), "accent");
        assert_eq!(lit.color_for(false, true), "#3b82f6");
        assert_eq!(lit.color_for(true, true), "#3b82f6");
        let hover_only = Divider {
            active: None,
            ..lit.clone()
        };
        assert_eq!(hover_only.color_for(false, true), "accent");
        let back: Divider = serde_json::from_str(&serde_json::to_string(&lit).unwrap()).unwrap();
        assert_eq!(back, lit);
    }
}
