use crate::layout::{Content, Kind, Node};
use crate::mods;
use crate::window::render::corners;
use crate::window::{AppWindow, LayoutPass, OverlayKind};
use crate::workspace::settings;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use serde_json::json;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

const POPUP_MARGIN: f32 = 8.0;

const TOAST_STACK_ID: &str = "toast-stack";

// Measure cards in the scrollable stack, then draw and hit-test each card in
// opening order with the other overlays.
struct OverlaySlot(Rc<RefCell<Option<StackedOverlay>>>);

struct StackedOverlay {
    element: AnyElement,
    offset: Point<Pixels>,
    clip: Option<ContentMask<Pixels>>,
}

impl OverlaySlot {
    fn new(element: impl IntoElement, namespace: Option<&'static str>) -> (Self, AnyElement) {
        let slot = Self(Rc::new(RefCell::new(Some(StackedOverlay {
            element: element.into_any_element(),
            offset: Point::default(),
            clip: None,
        }))));
        let card = slot.0.clone();
        let draw = canvas(
            move |_, window, cx| {
                let mut card = card.borrow_mut().take().unwrap();
                Self::in_stack(window, namespace, card.clip, |window| {
                    card.element.prepaint_at(card.offset, window, cx);
                });
                card
            },
            move |_, mut card, window, cx| {
                Self::in_stack(window, namespace, card.clip, |window| {
                    card.element.paint(window, cx)
                });
            },
        )
        .absolute()
        .into_any_element();
        (slot, draw)
    }

    fn in_stack(
        window: &mut Window,
        namespace: Option<&'static str>,
        clip: Option<ContentMask<Pixels>>,
        draw: impl FnOnce(&mut Window),
    ) {
        window.with_content_mask(clip, |window| match namespace {
            Some(id) => window.with_element_namespace(id, draw),
            None => draw(window),
        });
    }
}

impl Element for OverlaySlot {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (
            self.0
                .borrow_mut()
                .as_mut()
                .unwrap()
                .element
                .request_layout(window, cx),
            (),
        )
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        let mut slot = self.0.borrow_mut();
        let card = slot.as_mut().unwrap();
        card.offset = window.element_offset();
        card.clip = Some(window.content_mask());
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

pub(in crate::window) fn position_popup(at: Point<Pixels>, body: Stateful<Div>) -> Anchored {
    anchored()
        .position(point(
            at.x.max(px(POPUP_MARGIN)),
            at.y.max(px(POPUP_MARGIN)),
        ))
        .snap_to_window_with_margin(px(POPUP_MARGIN))
        .child(body)
}

/// An overlay's blocks get ids of their own (`<overlay>/<id>`), and its mods learn the overlay.
pub(in crate::window) fn overlay_layout(mut n: Node, overlay: &str) -> Node {
    fn walk(n: &mut Node, overlay: &str, seq: &mut usize) {
        *seq += 1;
        n.id = if n.id.is_empty() {
            format!("ov{overlay}/{seq}")
        } else {
            format!("ov{overlay}/{}", n.id)
        };
        if let Kind::Block {
            content: Content::Mod { props, .. },
        } = &mut n.kind
        {
            if !props.is_object() {
                *props = json!({});
            }
            props["overlay"] = json!(overlay);
        }
        for c in n.children_mut().into_iter().flatten() {
            walk(c, overlay, seq);
        }
    }
    walk(&mut n, overlay, &mut 0);
    n
}

impl AppWindow {
    pub(in crate::window) fn render_overlays(
        &self,
        viewport: Size<Pixels>,
        pass: &mut LayoutPass,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut windows = Vec::new();
        let mut overlays = Vec::new();
        let mut toasts = Vec::new();
        let inset = settings::z(16.0);
        let gap = settings::z(8.0);
        for o in &self.overlays {
            let id = o.id.clone();
            // Fit again on every resize/zoom; keep the requested size for when
            // space returns. Welcome is a movable frame, not a modal dialog.
            let span = |v: f32, full: Pixels| {
                let requested = if v <= 1.0 { full * v } else { settings::z(v) };
                if o.kind.modal_keys() || (o.frame && o.kind == OverlayKind::Window) {
                    requested.min((full - px(2.0 * POPUP_MARGIN)).max(px(1.0)))
                } else {
                    requested
                }
            };
            let (w, h) = (
                span(o.size.width, viewport.width),
                span(o.size.height, viewport.height),
            );
            let sized = |v: f32| v > 0.0 || o.kind != OverlayKind::Window;
            let content = match &o.layout {
                Some(l) => {
                    self.render_node(l, &HashSet::new(), None, corners::Scope::Disabled, pass, cx)
                }
                None => self.render_slot(&o.slot, cx),
            };
            let fit_toast = o.kind == OverlayKind::Toast && o.fit;
            let body = div()
                .id(SharedString::from(format!("ov-{}", o.id)))
                .track_focus(&o.focus)
                // In TYPE, Esc must reach the program inside a terminal peek.
                .when(
                    (o.layout.is_none() && o.kind.modal_keys())
                        || (o.id == "terminal-peek" && mods::whistle_normal()),
                    |d| d.key_context("Overlay"),
                )
                .when(sized(o.size.width), |d| d.w(w))
                .when(sized(o.size.height), |d| {
                    if o.fit { d.max_h(h) } else { d.h(h) }
                })
                .when(!o.bare, |d| {
                    d.bg(settings::color_or_literal("popover"))
                        .border_1()
                        .border_color(settings::color_or_literal("border"))
                        .rounded(settings::z(8.0))
                        .shadow_lg()
                })
                .overflow_hidden()
                .when(o.kind == OverlayKind::Toast && !fit_toast, |d| {
                    d.flex_none()
                })
                .when(fit_toast, |d| {
                    d.min_h(settings::z(72.0).min(h))
                        .max_w((viewport.width - inset * 2.0).max(px(1.0)))
                        .overflow_y_scroll()
                })
                .when(!fit_toast, |d| d.flex())
                .occlude()
                // The dialog may sit between a card and the stack's scroll area.
                .when(o.kind == OverlayKind::Toast, |d| {
                    d.on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                        let delta = event.delta.pixel_delta(window.line_height());
                        let dy = if delta.y.is_zero() { delta.x } else { delta.y };
                        let scroll = &this.toast_scroll;
                        let offset = scroll.offset();
                        let y = (offset.y + dy).clamp(-scroll.max_offset().y, px(0.0));
                        if y != offset.y {
                            scroll.set_offset(point(offset.x, y));
                            cx.notify();
                        }
                        cx.stop_propagation();
                    }))
                })
                .when(o.kind != OverlayKind::Window, |d| {
                    d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                })
                .child(content);
            let dismiss = || {
                let id = id.clone();
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    // Don't let this same press refocus the window or the terminal
                    // underneath after returning the keyboard to an inline editor.
                    if this.inline_focus.is_some() {
                        cx.stop_propagation();
                    }
                    this.close_overlay(&id, window, cx);
                })
            };
            match o.kind {
                OverlayKind::Window => windows.push(self.render_window(o, body, viewport, cx)),
                OverlayKind::Dialog => overlays.push(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(hsla(0.0, 0.0, 0.0, 0.35))
                        .occlude()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(!o.modal, |d| d.on_mouse_down(MouseButton::Left, dismiss()))
                        .child(body)
                        .into_any_element(),
                ),
                OverlayKind::Popup => {
                    let at = match o.top {
                        // Centered, hanging from `offset` px below the top (a drop-down from a bar).
                        Some(off) => point((viewport.width - w) / 2.0, settings::z(off)),
                        None => o.at,
                    };
                    overlays.push(
                        div()
                            .absolute()
                            .inset_0()
                            .when(self.inline_focus.is_some(), |d| d.occlude())
                            .on_mouse_down(MouseButton::Left, dismiss())
                            .on_mouse_down(MouseButton::Right, dismiss())
                            .child(position_popup(at, body))
                            .into_any_element(),
                    );
                }
                OverlayKind::Toast => {
                    let (slot, card) = OverlaySlot::new(body, Some(TOAST_STACK_ID));
                    toasts.push(slot);
                    overlays.push(card);
                }
            }
        }
        // The padding gives the cards' shadows room while keeping their positions.
        let shadow = px(16.0);
        windows.push(
            div()
                .absolute()
                .right(inset)
                .bottom(inset)
                .max_h((viewport.height - inset * 2.0).max(px(0.0)))
                .flex()
                .flex_col()
                .items_end()
                .gap(gap)
                .when(!toasts.is_empty(), |layer| {
                    layer.child(
                        div()
                            .id(TOAST_STACK_ID)
                            .p(shadow)
                            .m(-shadow)
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.toast_scroll)
                            .on_scroll(|_, _, cx| cx.stop_propagation())
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap(gap)
                            .children(toasts.into_iter().rev()),
                    )
                })
                .into_any_element(),
        );
        windows.extend(overlays);
        windows
    }
}
