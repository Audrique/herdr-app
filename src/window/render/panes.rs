use crate::layout::{Background as Paint, Node, PaneFrame};
use crate::model::Tab;
use crate::mods;
use crate::terminal::TerminalView;
use crate::window::AppWindow;
use crate::window::render::tree::{paint, shadow};
use crate::window::render::{corners, pane_size};
use crate::workspace::settings;
use gpui::*;
use std::collections::{HashMap, HashSet};

impl AppWindow {
    pub(in crate::window) fn focused_path(&self, window: &Window, cx: &App) -> HashSet<String> {
        let mut out = HashSet::new();
        // A mod block in the layout holding the keyboard: its `focus` looks, not the pane's.
        if let Some(path) = self
            .focused_block
            .as_ref()
            .and_then(|b| self.shown_chrome().path_to(b))
        {
            out.extend(path);
            return out;
        }
        if let Some(p) = &self.focused_pane {
            // Pane selection survives an input, float or dialog taking the keyboard.
            if self
                .pane_term(p)
                .is_some_and(|t| !t.view.read(cx).owns_keyboard_focus(window, cx))
            {
                return out;
            }
            if let Some(c) = self.model.active_tab()
                && let Some(path) = c.root.path_to(p)
            {
                out.extend(path);
            }
            out.insert(p.clone());
        }
        out
    }

    pub(in crate::window) fn whistle_selection(
        &self,
        outline: &crate::layout::SelectionOutline,
    ) -> Option<serde_json::Value> {
        let anchor = outline.whistle_anchor.as_deref()?;
        if !self.mod_block_shown(anchor) || self.copies.get(anchor)?.mount.is_err() {
            return None;
        }
        mods::shared("whistle").filter(|state| {
            state["v"] == 1
                && state["enabled"] == true
                && state["inert"].is_null()
                && (state["mode"] == "whistle" || state["utilityInput"].is_string())
        })
    }

    pub(in crate::window) fn selection_outline<'a>(
        &self,
        block: &str,
        outline: &'a crate::layout::SelectionOutline,
        tab: Option<&Tab>,
    ) -> Option<pane_size::Outline<'a>> {
        // The outline describes selection, even under a modal. Whistle can
        // change its published mode when the keyboard leaves its anchor.
        // TYPE in a utility belongs to its editor, not to the underlying pane.
        // A saved publication can outlive its mod. Only use it when the layout
        // has a live anchor. A visual range must belong to the active tab.
        if let Some(mut state) = self.whistle_selection(outline) {
            if state["onTerminal"].as_bool() != Some(true) || state["field"].as_str() != Some(block)
            {
                return None;
            }
            if let Some(tab) = tab
                && state["visual"]["kind"] == "pane"
                && state["visual"]["tab"] == tab.id
                && state["paneOutlines"].is_object()
            {
                return Some(pane_size::Outline::Panes(state["paneOutlines"].take()));
            }
            let color = if state["resize"].as_str() == Some("pane") {
                outline
                    .resize_color
                    .as_deref()
                    .unwrap_or(&outline.whistle_color)
            } else {
                outline.whistle_color.as_str()
            };
            return Some(pane_size::Outline::Single(color));
        }
        Some(pane_size::Outline::Single(&outline.type_color))
    }

    pub(in crate::window) fn pane_style(&self) -> Option<&PaneFrame> {
        self.shown_chrome()
            .visible_blocks()
            .into_iter()
            .find_map(Node::tab_frame)
    }

    /// The shown tab block's pane frame, if its panes are framed now: when
    /// the tab is split, or always with `lone`.
    pub(in crate::window) fn pane_frame(&self) -> Option<pane_size::TabFrame<'_>> {
        pane_size::TabFrame::for_tab(self.pane_style()?, self.model.active_tab()?)
    }

    pub(in crate::window) fn sync_terminal_padding(&self, cx: &mut Context<Self>) {
        let agent = self
            .agent_block()
            .and_then(|block| self.agent_view(&block, &self.shown_agent()?));
        // An agent block can show the same terminal with different framing.
        if let Some(agent) = agent {
            TerminalView::set_padding_extension(&agent.view, false, cx);
        }
        let mut backgrounds = HashMap::new();
        if let Some(tab) = self.model.active_tab().filter(|_| self.shows_tab()) {
            let frame = self.pane_frame();
            let square_frame = frame.is_some_and(|frame| frame.style.radius.unwrap_or(0.) == 0.);
            let paints_header = frame
                .and_then(|frame| frame.style.header.as_ref())
                .is_some_and(|header| header.program_background);
            for pane in tab
                .shown()
                .visible_blocks()
                .into_iter()
                .filter(|pane| pane.terminal().is_some())
            {
                if let Some(terminal) = self.pane_term(&pane.id) {
                    let extend = square_frame
                        && pane.radius.unwrap_or(0.) == 0.
                        && agent.is_none_or(|agent| agent.view != terminal.view);
                    let color = TerminalView::set_padding_extension(&terminal.view, extend, cx);
                    if paints_header && let Some(color) = color {
                        backgrounds.insert(
                            pane.id.clone(),
                            Self::veiled_program_background(
                                color,
                                self.veil(frame.and_then(|f| f.style.veil), &pane.id),
                            ),
                        );
                    }
                }
            }
        }
        if self.host.snapshots.publish_program_backgrounds(backgrounds) {
            self.refresh_snapshot_mods(cx);
        }
    }

    fn veiled_program_background(
        color: crate::terminal::vt::Rgb,
        veil: Option<f32>,
    ) -> crate::terminal::vt::Rgb {
        let Some(veil) = veil else { return color };
        let theme = crate::terminal::vt::theme().bg;
        let tint =
            |base, theme| (f32::from(base) * (1. - veil) + f32::from(theme) * veil).round() as u8;
        crate::terminal::vt::Rgb(
            tint(color.0, theme.0),
            tint(color.1, theme.1),
            tint(color.2, theme.2),
        )
    }

    /// A pane in its frame: the look, and the header mod above or below it
    /// (on hover: drawn over the terminal, so it never resizes).
    pub(in crate::window) fn frame_pane(
        &self,
        n: &Node,
        frame: pane_size::TabFrame<'_>,
        on: bool,
        inner: AnyElement,
        scope: corners::Scope<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let own_cover = scope.pane_cover();
        let cover = own_cover.as_ref().or_else(|| scope.active());
        let line = frame.pane_border(n, on);
        let line = line.as_deref();
        let f = frame.style;
        let group = SharedString::from(format!("pane-{}", n.id));
        let mut el = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            .group(group.clone());
        if let Some(r) = f.radius {
            el = el.rounded(settings::z(r));
        }
        if let Some(bg) = &f.background {
            el = paint(el, bg);
        }
        if let Some(l) = line {
            el = el
                .border(settings::z(l.width))
                .border_color(settings::color_or_literal(&l.color));
        }
        // A resting border in the frame's own opaque color is spacing, not a line. While a
        // program colors the header, that strip takes the program's color too, so nothing
        // shows between the tab, the header and the terminal. Drawn over the border only,
        // and only then: otherwise the frame draws exactly as before.
        let rim = match (&f.background, &f.border, &f.header, line) {
            (Some(Paint::Color(bg)), Some(border), Some(h), Some(l))
                if *bg == border.color
                    && l == border
                    && border.width > 0.
                    && h.program_background
                    && settings::color_or_literal(bg).a >= 1.
                    && f.radius.unwrap_or(0.) == 0.
                    && n.radius.unwrap_or(0.) == 0. =>
            {
                self.pane_term(&n.id)
                    .map(|term| (term.view.clone(), border.width))
            }
            _ => None,
        };
        if let Some(cover) = cover {
            // The rim's corners are cut with the rest; a line in the frame color has no arc to draw.
            el = cover.with_frame(el, f, if rim.is_some() { None } else { line });
        }
        let veil = self.veil(f.veil, &n.id);
        let finish = |el: Div| {
            let el = match rim {
                // After the frame, so the terminal has fitted this frame's grid when its color is read.
                Some((terminal, width)) => div().size_full().relative().child(el).child(
                    canvas(
                        move |_, _, cx| terminal.read(cx).program_background(),
                        move |b, color, window, _| {
                            use crate::terminal::hsla;
                            let Some(color) = color else { return };
                            let scale = window.scale_factor();
                            // GPUI's own border rounding, so the strip is exactly the border.
                            let w = gpui::px(
                                (corners::stroke_pixels(settings::z(width), scale) / scale)
                                    .min(f32::from(b.size.width) / 2.),
                            );
                            let edges = [
                                gpui::Bounds::new(b.origin, gpui::size(b.size.width, w)),
                                gpui::Bounds::new(
                                    gpui::point(b.origin.x, b.origin.y + b.size.height - w),
                                    gpui::size(b.size.width, w),
                                ),
                                gpui::Bounds::new(
                                    gpui::point(b.origin.x, b.origin.y + w),
                                    gpui::size(w, b.size.height - w - w),
                                ),
                                gpui::Bounds::new(
                                    gpui::point(b.origin.x + b.size.width - w, b.origin.y + w),
                                    gpui::size(w, b.size.height - w - w),
                                ),
                            ];
                            for edge in edges {
                                window.paint_quad(gpui::fill(edge, hsla(color)));
                                if let Some(v) = veil {
                                    window.paint_quad(gpui::fill(
                                        edge,
                                        hsla(crate::terminal::vt::theme().bg).opacity(v),
                                    ));
                                }
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                ),
                None => el,
            };
            match own_cover {
                Some(cover) => cover.wrap(el),
                None => el.into_any_element(),
            }
        };
        el = shadow(el, f.shadow.as_deref());
        let mut body = div().flex_1().min_h_0().flex().relative().child(inner);
        // No listeners, so no hitbox: clicks still reach the terminal below.
        // Use the terminal's opaque theme color even for transparent layouts.
        let veil_layer = |v| {
            div()
                .absolute()
                .inset_0()
                .bg(crate::terminal::hsla(crate::terminal::vt::theme().bg).opacity(v))
        };
        if let Some(v) = veil {
            body = body.child(veil_layer(v));
        }
        let Some(h) = &f.header else {
            return finish(el.child(body));
        };
        let mut head = div()
            .flex_none()
            .h(settings::z(pane_size::header_height(h)))
            .w_full()
            .flex();
        if h.program_background
            && f.radius.unwrap_or(0.) == 0.
            && n.radius.unwrap_or(0.) == 0.
            && let Some(term) = self.pane_term(&n.id)
        {
            let terminal = term.view.clone();
            let app = cx.entity().downgrade();
            let pane = n.id.clone();
            let body_view = terminal.clone();
            let snapshots = self.host.snapshots.clone();
            body = body.on_children_prepainted(move |_, window, cx| {
                let color = body_view
                    .read(cx)
                    .program_background()
                    .map(|color| Self::veiled_program_background(color, veil));
                if snapshots.publish_pane_program_background(&pane, color) {
                    let _ = app.update(cx, |this, cx| {
                        this.refresh_mods_matching(
                            mods::CopyHandle::snapshot_changed,
                            Some(window),
                            cx,
                        )
                    });
                }
            });
            head = head.relative().child(
                canvas(
                    move |_, _, cx| terminal.read(cx).program_background(),
                    move |bounds, color, window, _| {
                        if let Some(color) = color {
                            use crate::terminal::hsla;
                            window.paint_quad(gpui::fill(bounds, hsla(color)));
                            if let Some(v) = veil {
                                window.paint_quad(gpui::fill(
                                    bounds,
                                    hsla(crate::terminal::vt::theme().bg).opacity(v),
                                ));
                            }
                        }
                    },
                )
                .absolute()
                .inset_0(),
            );
            if !h.bottom() && !h.hover() {
                // Only the prepaint order changes: the body sizes its terminal
                // before the header needs the background for that frame.
                let image = matches!(f.background, Some(Paint::Image { .. }));
                el = el.with_dynamic_prepaint_order(move |_, _| {
                    if image {
                        smallvec::smallvec![0, 2, 1]
                    } else {
                        smallvec::smallvec![1, 0]
                    }
                });
            }
        }
        let head = head.child(self.render_slot(&format!("{}#frame", n.id), cx));
        if h.hover() {
            let head = head
                .absolute()
                .left_0()
                .right_0()
                .opacity(0.)
                .group_hover(group, |s| s.opacity(1.));
            let head = if h.bottom() {
                head.bottom_0()
            } else {
                head.top_0()
            };
            return finish(el.child(body).child(head));
        }
        finish(if h.bottom() {
            el.child(body).child(head)
        } else {
            el.child(head).child(body)
        })
    }

    /// How much a frame's `veil` fades this pane: the shown tab's panes but
    /// its selected one, none while it is zoomed.
    pub(in crate::window) fn veil(&self, veil: Option<f32>, pane: &str) -> Option<f32> {
        let v = veil?;
        let tab = self.model.active_tab()?;
        (!tab.is_zoomed() && tab.focused_pane() != Some(pane)).then_some(v.clamp(0., 1.))
    }
}
