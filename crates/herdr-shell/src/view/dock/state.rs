//! The tab bar gets a single group. The panel list adds placement and node
//! to each tab so the caller can locate it across the whole layout.
use gpui::App;
use gpui_base::dock::{
    DockArea, DockContext, DockPlacement, DropIndicator, DropPlaceholderBounds, PaneRef, PanelView,
    TabGroupContext,
};
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Serialize)]
struct Tab {
    id: u64,
    name: &'static str,
    index: usize,
    active: bool,
    visible: bool,
    closable: bool,
    zoomable: bool,
}

impl Tab {
    fn read(panel: &dyn PanelView, index: usize, active: bool, cx: &App) -> Self {
        Self {
            id: panel.panel_id(cx).as_u64(),
            name: panel.panel_name(cx),
            index,
            active,
            visible: panel.visible(cx),
            closable: panel.closable(cx),
            zoomable: panel.zoomable(cx),
        }
    }
}

#[derive(Serialize)]
pub(crate) struct LocatedTab {
    placement: DockPlacement,
    node: u64,
    #[serde(flatten)]
    tab: Tab,
}

/// Every region a panel can live in, in the order `panels()` reports them.
const PLACEMENTS: [DockPlacement; 4] = [
    DockPlacement::Center,
    DockPlacement::Left,
    DockPlacement::Right,
    DockPlacement::Bottom,
];

pub(crate) fn list_panels(area: &DockArea, cx: &App) -> Vec<LocatedTab> {
    let mut listed = Vec::new();
    for placement in PLACEMENTS {
        let Some(tree) = area.layout(placement) else {
            continue;
        };
        tree.root().walk(&mut |node| {
            let PaneRef::Tabs { panels, active_ix } = node.kind() else {
                return;
            };
            for (index, id) in panels.iter().enumerate() {
                if let Some(panel) = area.panel(*id) {
                    listed.push(LocatedTab {
                        placement,
                        node: node.id().as_u64(),
                        tab: Tab::read(panel.as_ref(), index, active_ix == index, cx),
                    });
                }
            }
        });
    }
    listed
}

pub(super) fn tab_group_data(group: &TabGroupContext, cx: &App) -> Value {
    let active = group.active_panel().map(|panel| panel.panel_id(cx));
    let tabs = group
        .panels()
        .iter()
        .enumerate()
        .map(|(index, panel)| {
            Tab::read(
                panel.as_ref(),
                index,
                Some(panel.panel_id(cx)) == active,
                cx,
            )
        })
        .collect::<Vec<_>>();
    json!({
        "node": group.node().as_u64(),
        "active_index": group.active_ix(),
        "zoomed": group.is_zoomed(),
        "collapsed": group.is_collapsed(),
        "locked": group.is_locked(),
        "draggable": group.is_draggable(),
        "droppable": group.is_droppable(),
        "closable": group.is_closable(),
        "tabs": tabs,
    })
}

pub(super) fn drop_indicator_data(indicator: &DropIndicator) -> Value {
    let placeholder = |bounds: DropPlaceholderBounds| {
        json!({
            "x": f32::from(bounds.origin().x),
            "y": f32::from(bounds.origin().y),
            "width": f32::from(bounds.size().width),
            "height": f32::from(bounds.size().height),
        })
    };
    let bounds = indicator.bounds();

    json!({
        "placement": indicator.placement().map(placement_name),
        "bounds": {
            "x": f32::from(bounds.origin.x),
            "y": f32::from(bounds.origin.y),
            "width": f32::from(bounds.size.width),
            "height": f32::from(bounds.size.height),
        },
        "from": placeholder(indicator.from()),
        "to": placeholder(indicator.to()),
    })
}

/// The word a split placement crosses as. Base's own spelling, lowercased,
/// which is also what a script writes for a dock placement.
fn placement_name(placement: gpui_base::Placement) -> &'static str {
    match placement {
        gpui_base::Placement::Left => "left",
        gpui_base::Placement::Right => "right",
        gpui_base::Placement::Top => "top",
        gpui_base::Placement::Bottom => "bottom",
    }
}

pub(super) fn dock_data(dock: &DockContext) -> Value {
    json!({
        "placement": dock.placement(),
        "size": f32::from(dock.size()),
        "open": dock.is_open(),
        "collapsible": dock.is_collapsible(),
    })
}
