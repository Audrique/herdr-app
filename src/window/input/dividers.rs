use crate::layout::{Axis, Background as Paint, Node, Size as Span};
use crate::window::render::pane_size;
use crate::window::{AppWindow, DividerResize, Drag};
use crate::workspace::settings;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use std::collections::HashSet;

pub(in crate::window) struct Dividers {
    // Narrow windows lay out the sheet vertically. Never write the
    // temporary height back into the panel's saved horizontal width.
    pub(in crate::window) stacked_share: f32,
    pub(in crate::window) drag: Option<Drag>,
    pub(in crate::window) hovered: HashSet<(String, usize)>,
    pub(in crate::window) hover_epoch: u64,
    pub(in crate::window) window_hovered: bool,
}

impl Default for Dividers {
    fn default() -> Self {
        Self {
            stacked_share: 0.5,
            drag: None,
            hovered: HashSet::new(),
            hover_epoch: 0,
            window_hovered: true,
        }
    }
}

const HANDLE: f32 = 6.0;

struct PanelSplit {
    axis: Axis,
    total: f32,
    current: f32,
    min: f32,
    max: f32,
}

impl PanelSplit {
    fn measure(main: &Node, panel: &Node, axis: Axis, total: f32, share: f32) -> Option<Self> {
        let (current, min, max) = match axis {
            Axis::Column => {
                // Leave room for the native surface and toolbar, and at
                // least a few lines of terminal on a short display.
                let max = (total - 96.).max(total * 0.5);
                (share * total, 200_f32.min(max), max)
            }
            Axis::Row => {
                let Span::Px { px } = panel.size? else {
                    return None;
                };
                let max = (total - main.min?).min(panel.max.unwrap_or(total));
                (px, panel.min?, max)
            }
        };
        (total > 0. && max >= min).then(|| Self {
            axis,
            total,
            current: current.clamp(min, max),
            min,
            max,
        })
    }

    fn moved(&self, direction: &str, amount: f32) -> Option<f32> {
        match (self.axis, direction) {
            (Axis::Row, "left") | (Axis::Column, "up") => Some(self.current + amount),
            (Axis::Row, "right") | (Axis::Column, "down") => Some(self.current - amount),
            _ => None,
        }
    }
}

// The three native buttons plus their trailing breathing room (also used by the tabs mod).
const TRAFFIC_LIGHT_WIDTH: f32 = 64.0;

pub(in crate::window) fn traffic_light_divider_inset(
    n: &Node,
    axis: Axis,
    index: usize,
    macos: bool,
    zoom: f32,
) -> f32 {
    if !macos || axis != Axis::Row || n.titlebar != Some(crate::layout::Titlebar::Layout) {
        return 0.0;
    }
    let Some([x, _]) = n.traffic_lights else {
        return 0.0;
    };
    let shown: Vec<_> = n.children().iter().filter(|child| !child.hidden).collect();
    let mut edge = n.padding.map_or(0.0, |padding| padding.axes().1)
        + index as f32 * (n.gap.unwrap_or(0.0) + n.divider.as_ref().map_or(0.0, |line| line.width));
    for child in shown.iter().take(index + 1) {
        let Some(Span::Px { px }) = child.size else {
            return 0.0;
        };
        edge += px;
    }
    if edge * zoom < x || edge * zoom > x + TRAFFIC_LIGHT_WIDTH {
        return 0.0;
    }
    // Keep the toolbar continuous above the rail; the divider starts with the content.
    shown
        .iter()
        .skip(index)
        .take(2)
        .filter_map(|column| {
            let header = column.children().iter().find(|child| !child.hidden)?;
            match header.size {
                Some(Span::Px { px }) if header.window_drag => Some(px),
                _ => None,
            }
        })
        .reduce(f32::min)
        .unwrap_or(0.0)
}

pub(in crate::window) fn separator_line(row: bool, width: f32, color: Hsla, top: f32) -> Div {
    div()
        .bg(color)
        .when(row, |d| d.w(px(width)))
        .when(row && top == 0.0, |d| d.h_full())
        .when(row && top > 0.0, |d| d.absolute().top(px(top)).bottom_0())
        .when(!row, |d| d.h(px(width)).w_full())
}

impl AppWindow {
    pub(in crate::window) fn reset_divider_interaction(&mut self) {
        self.dividers.drag = None;
        self.dividers.hovered.clear();
        // Recheck hover under a stationary pointer even if the new tree reuses node ids.
        self.dividers.hover_epoch += 1;
    }

    pub(in crate::window) fn separator(
        &self,
        n: &Node,
        axis: Axis,
        gap: f32,
        index: usize,
        rendered_dividers: &mut HashSet<(String, usize)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = axis == Axis::Row;
        let zoom = settings::zoom();
        let resizable = self.resizable_divider(n, index).is_some();
        let hover_key = (resizable && n.divider.as_ref().is_some_and(|d| d.hover.is_some()))
            .then(|| (n.id.clone(), index));
        let hovered = self.dividers.window_hovered
            && self.dividers.drag.is_none()
            && hover_key
                .as_ref()
                .is_some_and(|key| self.dividers.hovered.contains(key));
        let dragging = resizable
            && self
                .dividers
                .drag
                .as_ref()
                .is_some_and(|d| d.container == n.id && d.index == index && d.axis == axis);
        let line = n.divider.as_ref().map(|d| {
            (
                d.width * zoom,
                settings::color_or_literal(d.color_for(hovered, dragging)),
            )
        });
        let width = pane_size::separator_width(n, gap) * zoom;
        let mut sep = div()
            .flex_none()
            .relative()
            .flex()
            .items_center()
            .justify_center();
        sep = if row {
            sep.w(px(width)).h_full()
        } else {
            sep.h(px(width)).w_full()
        };
        if let Some((w, color)) = line {
            let top =
                traffic_light_divider_inset(n, axis, index, cfg!(target_os = "macos"), zoom) * zoom;
            if top > 0.0
                && let Some(Paint::Color(background)) = n
                    .children()
                    .iter()
                    .filter(|child| !child.hidden)
                    .nth(index)
                    .and_then(|child| child.background.as_ref())
            {
                sep = sep.bg(settings::color_or_literal(background));
            }
            sep = sep.child(separator_line(row, w, color, top));
        }
        if resizable {
            let container = n.id.clone();
            let hit = HANDLE.max(width);
            let tracks_drag_color = n
                .divider
                .as_ref()
                .is_some_and(|d| d.hover.is_some() || d.active.is_some());
            let handle = div()
                .absolute()
                .when(row, |d| {
                    d.top_0()
                        .bottom_0()
                        .left(px((width - hit) / 2.0))
                        .w(px(hit))
                        .cursor_col_resize()
                })
                .when(!row, |d| {
                    d.left_0()
                        .right_0()
                        .top(px((width - hit) / 2.0))
                        .h(px(hit))
                        .cursor_row_resize()
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        if let Some(space) = this.model.space_of(&container)
                            && this.require_document(space.machine.as_deref()).is_err()
                        {
                            return;
                        }
                        this.dividers.drag = Some(Drag {
                            container: container.clone(),
                            index,
                            axis,
                        });
                        cx.stop_propagation();
                        if tracks_drag_color {
                            cx.notify();
                        }
                    }),
                );
            if let Some(key) = hover_key {
                let epoch = self.dividers.hover_epoch;
                let id = SharedString::from(format!("divider-{epoch}-{}-{index}", n.id));
                rendered_dividers.insert(key.clone());
                sep = sep.child(handle.id(id).on_hover(cx.listener(
                    move |this, over: &bool, _, cx| {
                        if this.dividers.hover_epoch != epoch {
                            return;
                        }
                        let changed = if *over {
                            this.dividers.hovered.insert(key.clone())
                        } else {
                            this.dividers.hovered.remove(&key)
                        };
                        if changed {
                            cx.notify();
                        }
                    },
                )));
            } else {
                sep = sep.child(handle);
            }
        }
        sep.into_any_element()
    }

    pub(in crate::window) fn finish_divider_drag(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dividers.drag.take().is_some() {
            self.save_layout_changes();
            // Mods see the new sizes (the sidebar picks its rail by width).
            self.publish_snapshot(cx);
            self.flush_documents(false, window, cx);
            cx.notify();
        }
    }

    pub(in crate::window) fn resizable_divider<'a>(
        &self,
        node: &'a Node,
        index: usize,
    ) -> Option<(&'a Node, &'a Node, DividerResize)> {
        if !node.resizable() {
            return None;
        }
        let mut visible = node.children().iter().filter(|child| !child.hidden);
        let a = visible.nth(index)?;
        let b = visible.next()?;
        let resize = match (a.size, b.size) {
            (Some(Span::Px { .. }), _) => DividerResize::Before,
            (_, Some(Span::Px { .. })) => DividerResize::After,
            _ => DividerResize::Both,
        };
        let bound = match resize {
            DividerResize::Before => self.option_binds(&a.id, "size"),
            DividerResize::After => self.option_binds(&b.id, "size"),
            DividerResize::Both => {
                self.option_binds(&a.id, "size") || self.option_binds(&b.id, "size")
            }
        };
        (!bound).then_some((a, b, resize))
    }

    pub(in crate::window) fn move_panel_divider(&mut self, id: &str, direction: &str, amount: f32) {
        let chrome = self.shown_chrome();
        let Some(sheet) = chrome.find("sheet") else {
            return;
        };
        let Some((main, panel, DividerResize::After)) = self.resizable_divider(sheet, 0) else {
            return;
        };
        if self.layout_name != crate::workspace::MAIN
            || main.id != "main"
            || panel.id != "panel"
            || panel
                .find("panel-body")
                .filter(|stack| !stack.hidden)
                .and_then(Node::active_child)
                .is_none_or(|child| child.id != id)
        {
            return;
        }
        let bounds = self.bounds.borrow();
        let (Some(a), Some(b)) = (bounds.get(&main.id), bounds.get(&panel.id)) else {
            return;
        };
        let (axis, length) = if b.top() >= a.bottom() {
            (Axis::Column, a.size.height + b.size.height)
        } else {
            (Axis::Row, a.size.width + b.size.width)
        };
        drop(bounds);
        if let Some(split) = PanelSplit::measure(
            main,
            panel,
            axis,
            f32::from(length) / settings::zoom(),
            self.dividers.stacked_share,
        ) && let Some(size) = split.moved(direction, amount)
        {
            self.size_panel(split, size);
        }
    }

    fn size_panel(&mut self, split: PanelSplit, size: f32) {
        let size = size.round().clamp(split.min, split.max);
        if split.axis == Axis::Column {
            self.dividers.stacked_share = size / split.total;
            return;
        }
        for root in std::iter::once(&mut self.chrome)
            .chain(self.option_projection.as_mut().map(|p| &mut p.tree))
        {
            if let Some(panel) = root.find_mut("panel") {
                panel.size = Some(Span::Px { px: size });
            }
        }
    }

    pub(in crate::window) fn drag_to(&mut self, pos: Point<Pixels>) {
        let Some(d) = &self.dividers.drag else { return };
        let (container, index, axis) = (d.container.clone(), d.index, d.axis);
        let node = self
            .shown_chrome()
            .find(&container)
            .or_else(|| self.model.tabs().find_map(|tab| tab.root.find(&container)));
        let Some(node) = node else { return };
        let Some((a, b, resize)) = self.resizable_divider(node, index) else {
            return;
        };
        let bounds = self.bounds.borrow();
        let (Some(ba), Some(bb)) = (bounds.get(&a.id).copied(), bounds.get(&b.id).copied()) else {
            return;
        };
        drop(bounds);
        let (start, p) = match axis {
            Axis::Row => (f32::from(ba.left()), f32::from(pos.x)),
            Axis::Column => (f32::from(ba.top()), f32::from(pos.y)),
        };
        let (la, lb) = match axis {
            Axis::Row => (f32::from(ba.size.width), f32::from(bb.size.width)),
            Axis::Column => (f32::from(ba.size.height), f32::from(bb.size.height)),
        };
        // Measured on screen; sizes are stored as designed (unzoomed).
        let zoom = settings::zoom();
        let (la, lb, start, p) = (la / zoom, lb / zoom, start / zoom, p / zoom);
        let total = la + lb;
        if self.layout_name == crate::workspace::MAIN
            && container == "sheet"
            && a.id == "main"
            && b.id == "panel"
        {
            if (axis == Axis::Column) == (bb.top() >= ba.bottom())
                && let Some(split) =
                    PanelSplit::measure(a, b, axis, total, self.dividers.stacked_share)
            {
                self.size_panel(split, total - (p - start));
            }
            return;
        }
        // Squeezed and zero-size siblings cannot both keep the drag minimum.
        if total <= 48.0 {
            return;
        }
        let mut new_a = (p - start).clamp(24.0, total - 24.0);
        if let Some(min) = a.min {
            new_a = new_a.max(min);
        }
        if let Some(max) = a.max {
            new_a = new_a.min(max);
        }
        let new_a = new_a.min(total - 24.0);
        let (sa, sb) = (a.size, b.size);
        let (a_size, b_size) = match resize {
            DividerResize::Before => (Some(Span::Px { px: new_a.round() }), None),
            DividerResize::After => (
                None,
                Some(Span::Px {
                    px: (total - new_a).round(),
                }),
            ),
            DividerResize::Both => {
                let wa = match sa {
                    Some(Span::Weight { weight }) => weight,
                    _ => 1.0,
                };
                let wb = match sb {
                    Some(Span::Weight { weight }) => weight,
                    _ => 1.0,
                };
                let sum = wa + wb;
                (
                    Some(Span::Weight {
                        weight: sum * new_a / total,
                    }),
                    Some(Span::Weight {
                        weight: sum * (total - new_a) / total,
                    }),
                )
            }
        };
        let (a_id, b_id) = (a.id.clone(), b.id.clone());
        let resize = |parent: &mut Node| {
            if let Some(children) = parent.children_mut() {
                for (id, size) in [(&a_id, a_size), (&b_id, b_size)] {
                    if let Some(size) = size
                        && let Some(child) = children.iter_mut().find(|child| &child.id == id)
                    {
                        child.size = Some(size);
                    }
                }
            }
        };
        if let Some(parent) = self.chrome.find_mut(&container) {
            // The divider already excluded controlled sizes. Keep both trees
            // current without reapplying options between mouse events.
            resize(parent);
            if let Some(parent) = self
                .option_projection
                .as_mut()
                .and_then(|p| p.tree.find_mut(&container))
            {
                resize(parent);
            }
        } else if let Some(parent) = self.find_node_mut(&container) {
            resize(parent);
        }
    }
}
