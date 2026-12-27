use crate::layout::{Axis, Node};
use crate::model::Model;
use crate::window::{AppWindow, Drag, SwapBy};
use crate::workspace::settings;
use gpui::*;
use serde_json::Value;

/// Prefer the most recently focused pane along the nearest edge. Unvisited
/// panes fall back to overlap and layout order, ignoring subpixel split noise.
pub(in crate::window) fn nearest(
    cur: Bounds<Pixels>,
    dir: &str,
    candidates: impl IntoIterator<Item = (String, Bounds<Pixels>)>,
    history: &[String],
) -> Option<String> {
    let overlap = |a0: Pixels, a1: Pixels, b0: Pixels, b1: Pixels| {
        f32::from(a1.min(b1) - a0.max(b0)).max(0.0)
    };
    let cmp = |a: f32, b: f32| {
        if (a - b).abs() < 1.0 {
            std::cmp::Ordering::Equal
        } else {
            a.total_cmp(&b)
        }
    };
    candidates
        .into_iter()
        .filter_map(|(id, r)| {
            let (gap, ov) = match dir {
                "left" => (
                    f32::from(cur.left() - r.right()),
                    overlap(cur.top(), cur.bottom(), r.top(), r.bottom()),
                ),
                "right" => (
                    f32::from(r.left() - cur.right()),
                    overlap(cur.top(), cur.bottom(), r.top(), r.bottom()),
                ),
                "up" => (
                    f32::from(cur.top() - r.bottom()),
                    overlap(cur.left(), cur.right(), r.left(), r.right()),
                ),
                _ => (
                    f32::from(r.top() - cur.bottom()),
                    overlap(cur.left(), cur.right(), r.left(), r.right()),
                ),
            };
            let recent = history.iter().position(|pane| pane == &id);
            (gap > -2.0 && ov > 0.0).then_some((gap, recent, ov, id))
        })
        .reduce(|best, next| {
            if cmp(next.0, best.0)
                .then(best.1.cmp(&next.1))
                .then(cmp(best.2, next.2))
                .is_lt()
            {
                next
            } else {
                best
            }
        })
        .map(|(_, _, _, id)| id)
}

pub(in crate::window) fn swap_with_neighbor(
    model: &mut Model,
    from: &str,
    explicit: bool,
    neighbor: Option<String>,
) -> Result<(), String> {
    if explicit
        && model
            .tab_of(from)
            .and_then(|c| c.root.find(from))
            .is_none_or(|n| !n.is_pane())
    {
        return Err(format!("no pane {from:?}"));
    }
    let shown = model
        .active_tab()
        .is_some_and(|c| c.shown().visible_blocks().iter().any(|n| n.id == from));
    if explicit && !shown {
        return Err(format!(
            "pane.swap direction needs a pane in the shown tab, not {from:?}"
        ));
    }
    if let Some(to) = neighbor
        && let Some(ctx) = model.tab_of(from).map(|c| c.id.clone())
        && let Some(c) = model.tab_mut(&ctx)
    {
        c.root.swap(from, &to);
    }
    Ok(())
}

pub(in crate::window) fn swap_by(args: &Value) -> Result<SwapBy<'_>, String> {
    if args
        .get("direction")
        .is_some_and(|d| !d.is_string() && !d.is_null())
    {
        return Err("pane.swap direction must be a string (or null to omit it)".into());
    }
    match (
        AppWindow::text_arg(args, "direction"),
        AppWindow::text_arg(args, "target"),
    ) {
        (Some(_), Some(_)) => Err("pane.swap takes direction or target, not both".into()),
        (None, None) => Err("pane.swap needs direction or target".into()),
        (None, Some(target)) => Ok(SwapBy::Target(target)),
        (Some(dir @ ("left" | "right" | "up" | "down")), None) => Ok(SwapBy::Direction(dir)),
        (Some(dir), None) => Err(format!(
            "pane.swap direction is left, right, up or down, not {dir:?}"
        )),
    }
}

impl AppWindow {
    pub(in crate::window) fn find_node_mut(&mut self, id: &str) -> Option<&mut Node> {
        if self.chrome.find(id).is_some() {
            return self.chrome_mut().find_mut(id);
        }
        self.model
            .spaces
            .iter_mut()
            .flat_map(|p| p.tabs.iter_mut())
            .find_map(|c| c.root.find_mut(id))
    }

    /// The nearest visible pane, also considering focusable mods for `pane.go`.
    fn neighbor(&self, from: &str, dir: &str, use_history: bool) -> Option<String> {
        let bounds = self.bounds.borrow();
        let cur = *bounds.get(from)?;
        let mut candidates: Vec<String> = self
            .model
            .active_tab()
            .into_iter()
            .flat_map(|c| {
                c.shown()
                    .visible_blocks()
                    .into_iter()
                    .filter(|n| n.is_pane())
                    .map(|n| n.id.clone())
            })
            .collect();
        if use_history {
            candidates.extend(
                self.shown_chrome()
                    .visible_blocks()
                    .into_iter()
                    .filter(|n| self.focusable(&n.id))
                    .map(|n| n.id.clone()),
            );
        }
        let candidates = candidates
            .into_iter()
            .filter(|id| id != from)
            .filter_map(|id| Some((id.clone(), *bounds.get(&id)?)));
        nearest(
            cur,
            dir,
            candidates,
            if use_history { &self.pane_history } else { &[] },
        )
    }

    pub(in crate::window) fn go_target(&self, from: &str, dir: &str) -> Option<String> {
        self.model
            .active_tab()
            .filter(|tab| tab.zoomed.as_deref() == Some(from))
            .and_then(|tab| self.unzoomed_neighbor(tab, from, dir))
            .or_else(|| self.neighbor(from, dir, true))
    }

    /// `pane.go`: the nearest pane or focusable mod.
    pub(in crate::window) fn move_focus(
        &mut self,
        dir: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(from) = self
            .focused_block
            .clone()
            .or_else(|| self.model.focused_pane())
        else {
            return;
        };
        let to = self.go_target(&from, dir);
        let Some(to) = to else { return };
        if self.focusable(&to) {
            return self.focus_block(&to, window, cx);
        }
        self.focused_block = None;
        self.model.focus_pane(&to);
        self.focused_pane = None;
        self.sync_views(window, cx);
    }

    /// Moves the divider nearest a pane along `dir`'s axis, as a mouse drag would.
    /// The border moves in `dir` whichever side of it the pane is on (like tmux).
    pub(in crate::window) fn resize_pane(
        &mut self,
        pane: &str,
        dir: &str,
        amount: f32,
    ) -> Result<(), String> {
        let (axis, sign) = match dir {
            "left" => (Axis::Row, -1.0),
            "right" => (Axis::Row, 1.0),
            "up" => (Axis::Column, -1.0),
            "down" => (Axis::Column, 1.0),
            _ => {
                return Err(format!(
                    "direction must be left, right, up or down, not {dir:?}"
                ));
            }
        };
        let found = {
            let tab = self
                .model
                .tab_of(pane)
                .ok_or_else(|| format!("no pane {pane:?}"))?;
            // Measurements of a tab not drawn now are stale (or missing).
            if !self.shows_tab() || self.model.active_tab().map(|t| &t.id) != Some(&tab.id) {
                return Err("that pane isn't on screen".into());
            }
            if !tab
                .shown()
                .visible_blocks()
                .iter()
                .any(|node| node.id == pane && node.is_pane())
            {
                return Err("that pane isn't on screen".into());
            }
            if tab.zoomed.is_some() {
                return Ok(());
            }
            let root = &tab.root;
            let path = root
                .path_to(pane)
                .ok_or_else(|| format!("no pane {pane:?}"))?;
            let mut found = None;
            for i in (0..path.len().saturating_sub(1)).rev() {
                let Some(node) = root.find(&path[i]) else {
                    continue;
                };
                if node.axis() != Some(axis) || !node.resizable() {
                    continue;
                }
                let shown: Vec<&Node> = node.children().iter().filter(|c| !c.hidden).collect();
                if shown.len() < 2 {
                    continue;
                }
                let Some(idx) = shown.iter().position(|c| c.id == path[i + 1]) else {
                    continue;
                };
                let index = if sign > 0.0 {
                    if idx + 1 < shown.len() { idx } else { idx - 1 }
                } else if idx > 0 {
                    idx - 1
                } else {
                    idx
                };
                found = Some((node.id.clone(), index, shown[index].id.clone()));
                break;
            }
            found
        };
        // Nothing split that way: a no-op, like a keyboard resize in a terminal multiplexer.
        let Some((container, index, a_id)) = found else {
            return Ok(());
        };
        let b = self
            .bounds
            .borrow()
            .get(&a_id)
            .copied()
            .ok_or("that pane isn't on screen")?;
        let delta = px(sign * amount * settings::zoom());
        let pos = match axis {
            Axis::Row => point(b.right() + delta, b.top()),
            Axis::Column => point(b.left(), b.bottom() + delta),
        };
        self.dividers.drag = Some(Drag {
            container,
            index,
            axis,
        });
        self.drag_to(pos);
        self.dividers.drag = None;
        Ok(())
    }

    pub(in crate::window) fn swap_pane(
        &mut self,
        from: &str,
        explicit: bool,
        dir: &str,
    ) -> Result<(), String> {
        let neighbor = self.neighbor(from, dir, false);
        swap_with_neighbor(&mut self.model, from, explicit, neighbor)
    }
}
