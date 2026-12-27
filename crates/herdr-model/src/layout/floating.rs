use super::Content;
use serde::{Deserialize, Serialize};

/// Which side of its node a floating block sits on. Left/right make it
/// vertical, top/bottom horizontal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Top,
    #[default]
    Right,
    Bottom,
    Left,
}

impl Edge {
    pub fn vertical(self) -> bool {
        matches!(self, Edge::Left | Edge::Right)
    }
}

/// Where along its edge a floating block sits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    Start,
    #[default]
    Center,
    End,
}

/// A block floating over a node, snapped to one of its edges. People drag it
/// to another edge or corner; it sizes to its content.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Float {
    pub id: String,
    pub content: Content,
    #[serde(default)]
    pub edge: Edge,
    #[serde(default)]
    pub align: Align,
    /// On a side edge: a drawer showing this many px next to the edge until
    /// hovered, then sliding fully open. None: always fully shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peek: Option<f32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

/// Where a floating block dropped with its center at `(x, y)` (relative to its
/// node, `w` × `h`) settles: the nearest edge, and the third along it.
pub fn snap(x: f32, y: f32, w: f32, h: f32) -> (Edge, Align) {
    let (x, y) = (x.clamp(0.0, w), y.clamp(0.0, h));
    // Distances as shares of the node, so wide windows don't favor top and bottom.
    let (fx, fy) = (x / w.max(1.0), y / h.max(1.0));
    let edge = [
        (Edge::Left, fx),
        (Edge::Right, 1.0 - fx),
        (Edge::Top, fy),
        (Edge::Bottom, 1.0 - fy),
    ]
    .into_iter()
    .min_by(|a, b| a.1.total_cmp(&b.1))
    .map(|(e, _)| e)
    .unwrap_or_default();
    let along = if edge.vertical() { fy } else { fx };
    let align = if along < 1.0 / 3.0 {
        Align::Start
    } else if along > 2.0 / 3.0 {
        Align::End
    } else {
        Align::Center
    };
    (edge, align)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Node;

    #[test]
    fn floats_snap_to_the_nearest_edge_and_third() {
        assert_eq!(
            snap(10.0, 400.0, 1200.0, 800.0),
            (Edge::Left, Align::Center)
        );
        assert_eq!(
            snap(1190.0, 20.0, 1200.0, 800.0),
            (Edge::Right, Align::Start)
        );
        assert_eq!(snap(600.0, 5.0, 1200.0, 800.0), (Edge::Top, Align::Center));
        assert_eq!(
            snap(1000.0, 790.0, 1200.0, 800.0),
            (Edge::Bottom, Align::End)
        );
        assert_eq!(snap(-50.0, 900.0, 1200.0, 800.0).1, Align::End);
    }

    #[test]
    fn floats_round_trip() {
        let json = r#"{ "id": "root", "type": "block", "content": {"agent": "focused"},
      "floating": [ { "id": "team", "content": {"mod": "team"}, "edge": "left" } ] }"#;
        let n: Node = serde_json::from_str(json).unwrap();
        assert_eq!(
            n.content(),
            Some(&Content::Agent {
                agent: "focused".into()
            })
        );
        assert_eq!(
            (n.floating[0].edge, n.floating[0].align),
            (Edge::Left, Align::Center)
        );
        let back: Node = serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap();
        assert_eq!(back, n);
    }
}
