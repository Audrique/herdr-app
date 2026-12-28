use crate::layout::{
    Axis, Background as Paint, Content, Fit, HeaderContent, Kind, Node, Size as Span,
};
use crate::window::input::terminal_block;
use crate::window::render::{corners, pane_size};
use crate::window::{AppWindow, LayoutPass, MountedMod, key_context, shown_terminal};
use crate::workspace::settings;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use serde_json::json;
use std::collections::HashSet;

pub(in crate::window) fn sized(slot: Div, n: &Node, axis: Axis, total_weight: f32) -> Div {
    let mut slot = slot;
    let row = axis == Axis::Row;
    match n.split_size() {
        Span::Px { px: v } => {
            slot = slot.flex_none();
            slot = if row {
                slot.w(settings::z(v)).h_full()
            } else {
                slot.h(settings::z(v)).w_full()
            };
        }
        Span::Weight { weight } => {
            let s = slot.style();
            s.flex_grow = Some(weight / total_weight);
            s.flex_shrink = Some(1.0);
            s.flex_basis = Some(relative(0.).into());
            slot = if row { slot.h_full() } else { slot.w_full() };
        }
    }
    if let Some(min) = n.min {
        slot = if row {
            slot.min_w(settings::z(min))
        } else {
            slot.min_h(settings::z(min))
        };
    }
    if let Some(max) = n.max {
        slot = if row {
            slot.max_w(settings::z(max))
        } else {
            slot.max_h(settings::z(max))
        };
    }
    slot
}

pub(in crate::window) fn apply_look(el: Div, n: &Node, focused: bool) -> Div {
    let mut el = el;
    let focus = n.focus.as_ref().filter(|_| focused);
    if let Some(bg) = focus.and_then(|f| f.background.as_ref()) {
        el = el.bg(settings::color_or_literal(bg));
    } else if let Some(bg) = &n.background {
        el = paint(el, bg);
    }
    if let Some(line) = pane_size::node_border(n, focused) {
        el = el
            .border(settings::z(line.width))
            .border_color(settings::color_or_literal(&line.color));
    }
    if let Some(r) = n.radius {
        el = el.rounded(settings::z(r));
    }
    if n.padding.is_some() {
        let (y, x) = pane_size::padding(n);
        el = el.py(settings::z(y)).px(settings::z(x));
    }
    shadow(el, n.shadow.as_deref())
}

/// A color or gradient paints the element; an image is a layer behind
/// whatever comes after it (call before adding content).
pub(in crate::window) fn paint(el: Div, bg: &Paint) -> Div {
    match bg {
        Paint::Color(name) => el.bg(settings::color_or_literal(name)),
        Paint::Gradient {
            gradient: [a, b],
            angle,
        } => el.bg(linear_gradient(
            *angle,
            linear_color_stop(settings::color_or_literal(a), 0.),
            linear_color_stop(settings::color_or_literal(b), 1.),
        )),
        Paint::Image { image, fit } => {
            let fit = match fit {
                Fit::Cover => ObjectFit::Cover,
                Fit::Contain => ObjectFit::Contain,
            };
            el.child(
                img(crate::workspace::app_dir().join(image))
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .object_fit(fit),
            )
        }
    }
}

pub(in crate::window) fn shadow(el: Div, s: Option<&str>) -> Div {
    match s {
        Some("sm") => el.shadow_sm(),
        Some("md") => el.shadow_md(),
        Some("lg") => el.shadow_lg(),
        _ => el,
    }
}

impl AppWindow {
    /// `frame`: how panes are wrapped here (inside a framed tab), else None.
    pub(in crate::window) fn render_node(
        &self,
        n: &Node,
        focused: &HashSet<String>,
        frame: Option<pane_size::TabFrame<'_>>,
        scope: corners::Scope<'_>,
        pass: &mut LayoutPass,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let own_cover = corners::Cover::new(n, scope);
        let scope = own_cover
            .as_ref()
            .map_or_else(|| scope.below(n), corners::Scope::Active);
        let mut el = div().relative().overflow_hidden().size_full().flex();
        let bounds_map = self.bounds.clone();
        let id = n.id.clone();
        el = el.child(
            canvas(
                move |b, _, _| {
                    bounds_map.borrow_mut().insert(id, b);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );
        el = apply_look(el, n, focused.contains(&n.id));
        if let Some(cover) = scope.active()
            && corners::conflicting_look(n)
        {
            el = cover.with_conflict(el);
        }
        if n.window_drag {
            el = self.window_drag(el, cx);
        }
        let el = match &n.kind {
            Kind::Block { content } => {
                let inner = self.render_block(n, content, focused, scope, pass, cx);
                if n.is_pane() {
                    let pane = n.id.clone();
                    let el =
                        el.on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, _| {
                            if this.host.keyboard.navigating()
                                && ev.pressed_button.is_none()
                                && this.whistle_pane_hover.as_ref() != Some(&pane)
                                && !this.overlays.iter().any(|o| o.kind.modal_keys())
                            {
                                this.whistle_pane_hover = Some(pane.clone());
                            }
                        }));
                    match frame {
                        Some(f) => el.child(self.frame_pane(
                            n,
                            f,
                            focused.contains(&n.id),
                            inner,
                            scope,
                            cx,
                        )),
                        None => el.child(match scope.pane_cover() {
                            Some(cover) => cover.wrap(inner),
                            None => inner,
                        }),
                    }
                } else {
                    el.child(inner)
                }
            }
            Kind::Row { children } | Kind::Column { children } => {
                let stacked = n.id == "sheet" && pass.sheet.as_ref().is_some_and(|s| s.stacked);
                let axis = if stacked {
                    Axis::Column
                } else {
                    n.axis().unwrap()
                };
                el = if axis == Axis::Row {
                    el.flex_row()
                } else {
                    el.flex_col()
                };
                let shown: Vec<&Node> = children.iter().filter(|c| !c.hidden).collect();
                let gap = pane_size::gap(n, frame.map(|f| f.style));
                // Weights are shares of what the fixed-size siblings leave, so they always fill it.
                let total: f32 = shown
                    .iter()
                    .filter_map(|child| match child.split_size() {
                        Span::Weight { weight } => Some(weight),
                        Span::Px { .. } => None,
                    })
                    .sum::<f32>()
                    .max(f32::EPSILON);
                for (i, child) in shown.iter().enumerate() {
                    if i > 0 {
                        el = el.child(self.separator(n, axis, gap, i - 1, &mut pass.dividers, cx));
                    }
                    // No clipping here: a child's shadow may fall outside it (the child clips itself).
                    let mut slot = div().relative().flex().min_w_0().min_h_0();
                    slot = if stacked {
                        // Width preferences (including min/max) aren't heights.
                        let share = self.dividers.stacked_share;
                        let mut slot = slot.flex_1().w_full();
                        slot.style().flex_grow = Some(if child.id == "panel" {
                            share
                        } else {
                            1. - share
                        });
                        slot
                    } else {
                        let slot = sized(slot, child, axis, total);
                        match (&pass.sheet, n.id.as_str(), child.id.as_str()) {
                            (Some(fit), "root", "work") => slot.min_w(settings::z(fit.min_work)),
                            (Some(_), "root", "sidebar") | (Some(_), "sheet", "panel") => {
                                slot.flex_shrink_1()
                            }
                            (Some(_), "sheet", "main") if shown.len() == 1 => slot.min_w_0(),
                            _ => slot,
                        }
                    };
                    el = el.child(
                        slot.child(self.render_node(child, focused, frame, scope, pass, cx)),
                    );
                }
                el
            }
            Kind::Stack { header, .. } => {
                el = el.flex_col();
                let head = header.as_ref().map(|h| {
                    let height = pane_size::header_height(h);
                    let head: AnyElement = match &h.content {
                        HeaderContent::Mod { .. } => {
                            self.render_slot(&format!("{}#header", n.id), cx)
                        }
                        HeaderContent::Builtin(_) => self.builtin_tabs(n, cx),
                    };
                    (
                        h.bottom(),
                        div()
                            .flex_none()
                            .h(settings::z(height))
                            .w_full()
                            .flex()
                            .child(head),
                    )
                });
                let body = match n.active_child() {
                    Some(child) => self.render_node(child, focused, frame, scope, pass, cx),
                    None => div().into_any_element(),
                };
                let body = div().flex_1().min_h_0().flex().child(body);
                match head {
                    Some((true, head)) => el.child(body).child(head),
                    Some((false, head)) => el.child(head).child(body),
                    None => el.child(body),
                }
            }
        };
        let row = frame
            .and_then(|f| f.style.header.as_ref())
            .filter(|h| !h.bottom() && !h.hover())
            .map(pane_size::header_height);
        let el = el
            .children(self.render_floats(n, cx))
            .children(self.pane_grip(&n.id, row, cx));
        match own_cover {
            Some(cover) => cover.wrap(el),
            None => el.into_any_element(),
        }
    }

    pub(super) fn render_block(
        &self,
        n: &Node,
        content: &Content,
        focused: &HashSet<String>,
        scope: corners::Scope<'_>,
        pass: &mut LayoutPass,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match content {
            Content::Terminal { .. } => match self.pane_term(&n.id) {
                Some(t) => {
                    let id = n.id.clone();
                    div()
                        .size_full()
                        .on_any_mouse_down(cx.listener(move |this, _, _, cx| {
                            // Overlay terminals keep their own focus; chrome blocks share the pane focus API.
                            if this.focused_pane.as_deref() != Some(id.as_str())
                                && (this.model.tab_of(&id).is_some()
                                    || terminal_block(this.shown_chrome(), Some(&id)).is_some())
                            {
                                this.model.focus_pane(&id);
                                this.focused_pane = Some(id.clone());
                                this.synced_model_pane = this.model.focused_pane();
                                this.publish_snapshot(cx);
                                this.save_layout_changes();
                                cx.notify();
                            }
                        }))
                        .child(shown_terminal(&t.view, cx))
                        .into_any_element()
                }
                None => div().into_any_element(),
            },
            Content::Mod { .. } => self.render_slot(&n.id, cx),
            Content::Agent { .. } => match self.shown_agent() {
                Some(addr) => match self.agent_view(&n.id, &addr) {
                    Some(t) => div()
                        .size_full()
                        .child(shown_terminal(&t.view, cx))
                        .into_any_element(),
                    None => div().into_any_element(),
                },
                None => div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(settings::color_or_literal("dim"))
                    .child("no agents yet. start claude, codex or pi in a terminal")
                    .into_any_element(),
            },
            Content::Tab { pane, .. } => {
                let body = match self.model.active_tab() {
                    Some(tab) => {
                        let style = self.pane_style();
                        let frame =
                            style.and_then(|style| pane_size::TabFrame::for_tab(style, tab));
                        let outline = frame
                            .and_then(pane_size::TabFrame::selection_outline)
                            .and_then(|style| self.selection_outline(&n.id, style, Some(tab)));
                        let selected = outline.as_ref().and_then(|_| tab.focused_pane());
                        let frame =
                            frame.map(|frame| frame.with_selection(selected.zip(outline.as_ref())));
                        let tab_scope = match (pane.as_deref(), style) {
                            (Some(pane), Some(style)) if std::ptr::eq(pane, style) => {
                                scope.for_tab(n, &tab.root, style)
                            }
                            _ => scope,
                        };
                        self.render_node(tab.shown(), focused, frame, tab_scope, pass, cx)
                    }
                    None if self
                        .documents
                        .get("")
                        .is_some_and(|s| s.layout() == "loading") =>
                    {
                        div().size_full().into_any_element()
                    }
                    None => {
                        let main = self.layout_name == "main";
                        let shortcut = self
                            .host
                            .shortcuts
                            .listing()
                            .iter()
                            .find(|(section, _, action)| {
                                section == "global" && action == "space.new"
                            })
                            .map(|(_, key, _)| crate::keys::shortcut_label(key));
                        let hint = match (main, shortcut) {
                            (true, Some(key)) => format!(
                                "Press {key} to open a session, or use + beside Spaces to save a project folder."
                            ),
                            (true, None) => "Use + beside Spaces to save a project folder.".into(),
                            (false, Some(key)) => format!("Press {key} to create a space."),
                            (false, None) => {
                                "A space keeps a folder, its terminals, and its agents together."
                                    .into()
                            }
                        };
                        // Before the first session there is no tab frame to paint the selection.
                        let selection = pane.as_ref().and_then(|style| {
                            let line = style.border.as_ref().filter(|l| l.width > 0.)?;
                            let pane_size::Outline::Single(color) = self.selection_outline(
                                &n.id,
                                style.selection_outline.as_ref()?,
                                None,
                            )?
                            else {
                                return None;
                            };
                            Some((line.width, color))
                        });
                        let surface = settings::color_or_literal("surface");
                        let opacity = settings::get().terminal_opacity;
                        let radius = settings::z(
                            pane.as_ref()
                                .and_then(|frame| frame.radius)
                                .unwrap_or_default(),
                        );
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(surface.opacity(opacity))
                            .rounded(radius)
                            .when_some(selection, |el, (width, color)| {
                                el.border(settings::z(width))
                                    .border_color(settings::color_or_literal(color))
                            })
                            .child(
                                div()
                                    .w_full()
                                    .max_w(settings::z(420.0))
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap(settings::z(8.0))
                                    .p(settings::z(12.0))
                                    .text_center()
                                    .whitespace_normal()
                                    .when(opacity < 1.0, |d| d.bg(surface).rounded(radius))
                                    .child(
                                        div()
                                            .text_size(settings::z(16.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(settings::color_or_literal("foreground"))
                                            .child(if main {
                                                "No session open"
                                            } else {
                                                "No space open"
                                            }),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .text_size(settings::z(13.0))
                                            .text_color(settings::color_or_literal("muted"))
                                            .child(hint),
                                    ),
                            )
                            .into_any_element()
                    }
                };
                if let Some(cover) = scope.active()
                    && let Some(style) = self.pane_style()
                {
                    // Check the tab area's content box even when no frame is drawn.
                    cover
                        .with_frame(div().size_full().flex().child(body), style, None)
                        .into_any_element()
                } else {
                    body
                }
            }
        }
    }

    pub(in crate::window) fn render_slot(&self, slot: &str, cx: &mut Context<Self>) -> AnyElement {
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        if slot == "browser"
            && let Some(browser) = self.browser.active()
        {
            return browser.render(self, cx);
        }
        let in_overlay = slot.starts_with("overlay:")
            || self
                .overlays
                .iter()
                .any(|o| o.layout.as_ref().is_some_and(|l| l.find(slot).is_some()));
        // A mod that is a pane in a tab: a click makes it the focused pane, and the
        // keyboard is its own (an editor, a board), like a terminal's.
        let in_pane = self.model.tab_of(slot).is_some();
        match self.copies.get(slot) {
            Some(MountedMod {
                mount: Ok(live),
                inst,
                ..
            }) => div()
                .size_full()
                .key_context(key_context("Mod", "mod", &inst.name))
                .when(in_pane, |d| {
                    let id = slot.to_owned();
                    d.on_any_mouse_down(cx.listener(move |this, _, _, cx| {
                        if this.focused_pane.as_deref() != Some(id.as_str()) {
                            this.model.focus_pane(&id);
                            this.focused_pane = Some(id.clone());
                            this.publish_snapshot(cx);
                            this.save_layout_changes();
                            cx.notify();
                        }
                    }))
                })
                // Bare layout clicks leave the keyboard with the pane, but an input
                // or other focusable control owns the keyboard once it takes focus.
                .when(!in_overlay && !in_pane, |d| {
                    d.capture_any_mouse_down(cx.listener(|_, _, window, cx| {
                        cx.defer_in(window, |this, window, cx| this.refocus_pane(window, cx));
                    }))
                })
                // Popups size to their content, up to the window: a column, so a mod
                // root with `min_h(0)` can shrink and scroll. Layout mods fill their block.
                // Not cached here: ShellRoot caches the mod's view itself and draws its
                // spinners over it, waking only itself (GPUI rebuilds all under a cached
                // view that changed, so a spinner step would rebuild the mod).
                .map(|d| {
                    if in_overlay {
                        d.h_auto()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(live.root.clone())
                    } else {
                        d.child(live.root.clone())
                    }
                })
                .into_any_element(),
            Some(MountedMod {
                mount: Err(error),
                inst,
            }) => div()
                .id(SharedString::from(format!("err-{slot}")))
                .size_full()
                .p_2()
                .text_xs()
                .text_color(settings::color_or_literal("blocked"))
                .overflow_y_scroll()
                .child(format!(
                    "{} did not load:\n\n{}\n\nFix the files; Herdr retries on save.",
                    inst.name, error
                ))
                .into_any_element(),
            None => div().into_any_element(),
        }
    }

    /// Plain fallback for `"header": { "content": "tabs" }`.
    fn builtin_tabs(&self, n: &Node, cx: &mut Context<Self>) -> AnyElement {
        let active = n.active_child().map(|c| c.id.clone());
        let stack = n.id.clone();
        let mut row = div()
            .size_full()
            .flex()
            .flex_row()
            .bg(settings::color_or_literal("surface"))
            .text_xs();
        for (i, ch) in n.children().iter().enumerate() {
            let (s, id) = (stack.clone(), ch.id.clone());
            let on = active.as_deref() == Some(ch.id.as_str());
            row = row.child(
                div()
                    .id(SharedString::from(format!("tab-{}", ch.id)))
                    .px_3()
                    .flex()
                    .items_center()
                    .text_color(if on {
                        settings::color_or_literal("foreground")
                    } else {
                        settings::color_or_literal("muted")
                    })
                    .when(on, |d| d.bg(settings::color_or_literal("raised")))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.run("layout.select", json!({ "stack": s, "child": id }), w, cx)
                    }))
                    .child(ch.title.clone().unwrap_or_else(|| (i + 1).to_string())),
            );
        }
        row.into_any_element()
    }
}
