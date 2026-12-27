//! Render errors keep the last good frame interactive. First-load failures
//! use the whole view and offer the original diagnostics for copying.
use gpui::{
    AnyElement, App, BorderStyle, Bounds, ClipboardItem, Corners, Edges, Element, ElementId,
    Entity, GlobalElementId, Hitbox, Hsla, InspectorElementId, InteractiveElement, IntoElement,
    LayoutId, PaintQuad, ParentElement, Pixels, Point, SharedString, StatefulInteractiveElement,
    Styled, StyledText, Window, div, px, relative, rems, transparent_black,
};
use gpui_base::{
    Button, ColorTokens, TextSelectionHandle, TextSelectionRegistration, TextSelectionRun,
};
use std::ops::Range;

pub(super) fn error_banner(message: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let defaults = ColorTokens::default();
    let surface = token("surface", defaults.surface);
    let foreground = token("foreground", defaults.foreground);
    let muted = token("muted_foreground", defaults.muted_foreground);
    let border = token("border", defaults.border);
    let accent = token("destructive", defaults.destructive);

    let copied =
        window.use_keyed_state(SharedString::from("shell-banner-copied"), cx, |_, _| false);
    let is_copied = copied.read(cx).to_owned();
    let payload = format!("This view could not be re-rendered\n\n{message}");

    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .flex()
        .flex_col()
        .bg(surface)
        .border_b_1()
        .border_color(border)
        .child(div().h(px(2.)).w_full().bg(accent))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(rems(1.))
                .px(rems(1.))
                .py(rems(0.625))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(rems(0.125))
                        .child(
                            div()
                                .text_size(rems(0.75))
                                .line_height(relative(1.4))
                                .text_color(foreground)
                                .child(SharedString::from(
                                    "This view could not be re-rendered; showing the last \
                                     version that worked",
                                )),
                        )
                        .child(
                            div()
                                .text_size(rems(0.6875))
                                .line_height(relative(1.45))
                                .text_color(muted)
                                .child(SharedString::from(first_line(message))),
                        ),
                )
                .child(copy_button(
                    copied, is_copied, payload, foreground, border, muted,
                )),
        )
        .into_any_element()
}

fn first_line(message: &str) -> String {
    relative_error_paths(message.lines().next().unwrap_or(message))
}

fn relative_error_paths(message: &str) -> String {
    let Ok(current_dir) = std::env::current_dir() else {
        return message.to_owned();
    };
    let root = current_dir.to_string_lossy();
    message.replace(&format!("{root}/"), "")
}

fn system_monospace_font() -> &'static str {
    if cfg!(target_os = "macos") {
        "Menlo"
    } else if cfg!(target_os = "windows") {
        "Consolas"
    } else {
        "DejaVu Sans Mono"
    }
}

pub(super) fn error_overlay(message: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    failure_surface(
        "This view could not be rendered",
        message,
        "Fix the script and save; the view re-renders on the next change.",
        window,
        cx,
    )
}

/// A full-view diagnostic for startup and render failures. Only displayed paths are abbreviated.
pub fn failure_surface(
    heading: &str,
    message: &str,
    recovery: &str,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let defaults = ColorTokens::default();
    let background = token("background", defaults.background);
    let surface = token("surface", defaults.surface);
    let foreground = token("foreground", defaults.foreground);
    let muted = token("muted_foreground", defaults.muted_foreground);
    let border = token("border", defaults.border);
    let accent = token("destructive", defaults.destructive);

    let copied =
        window.use_keyed_state(SharedString::from("shell-failure-copied"), cx, |_, _| false);
    let is_copied = copied.read(cx).to_owned();
    let payload = format!("{heading}\n\n{message}");
    let displayed_message = relative_error_paths(message);
    let selection = window.use_keyed_state(
        SharedString::from("shell-failure-selection"),
        cx,
        |_, cx| TextSelectionHandle::new(displayed_message.clone(), cx),
    );
    let selection = selection.read(cx).clone();

    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(background)
        .p(rems(2.))
        .child(
            div()
                .flex()
                .flex_col()
                .w_full()
                .max_w(rems(42.))
                .bg(surface)
                .border_1()
                .border_color(border)
                .child(div().h(px(2.)).w_full().bg(accent))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(rems(0.625))
                        .p(rems(1.25))
                        .child(
                            div()
                                .text_size(rems(0.875))
                                .line_height(relative(1.4))
                                .text_color(foreground)
                                .child(SharedString::from(heading.to_owned())),
                        )
                        .child(
                            div()
                                .id("shell-failure-detail")
                                .max_h(rems(18.))
                                .overflow_y_scroll()
                                .font_family(system_monospace_font())
                                .text_size(rems(0.75))
                                .line_height(relative(1.5))
                                .text_color(muted)
                                .child(FailureDetailText::new(selection, displayed_message)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(rems(1.))
                                .pt(rems(0.75))
                                .border_t_1()
                                .border_color(border)
                                .child(
                                    div()
                                        .text_size(rems(0.75))
                                        .line_height(relative(1.5))
                                        .text_color(muted)
                                        .child(SharedString::from(recovery.to_owned())),
                                )
                                .child(copy_button(
                                    copied, is_copied, payload, foreground, border, muted,
                                )),
                        ),
                ),
        )
        .into_any_element()
}

struct FailureDetailText {
    selection: TextSelectionHandle,
    text: SharedString,
    styled_text: StyledText,
}

impl FailureDetailText {
    fn new(selection: TextSelectionHandle, text: impl Into<SharedString>) -> Self {
        let text = text.into();
        Self {
            selection,
            styled_text: StyledText::new(text.clone()),
            text,
        }
    }
}

impl Element for FailureDetailText {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.styled_text
            .request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        self.styled_text
            .prepaint(id, inspector_id, bounds, &mut (), window, cx);
        let hitbox = window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal);
        let registration = TextSelectionRegistration::new(hitbox.clone(), bounds)
            .with_text_bounds(vec![bounds])
            .with_rendered_element(&self.selection, window, cx);
        self.selection.register(registration, window, cx);
        hitbox
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.styled_text.layout().clone();
        let projection = self.selection.update_runs(
            &[TextSelectionRun::new(
                self.text.clone(),
                layout.clone(),
                bounds,
            )],
            cx,
        );
        if let Some(range) = projection.ranges().first().and_then(Clone::clone) {
            paint_selection(&layout, range, window);
        }
        self.styled_text
            .paint(id, inspector_id, bounds, &mut (), &mut (), window, cx);
    }
}

fn paint_selection(layout: &gpui::TextLayout, range: Range<usize>, window: &mut Window) {
    let (Some(start), Some(end)) = (
        layout.position_for_index(range.start),
        layout.position_for_index(range.end),
    ) else {
        return;
    };
    let line_height = layout.line_height();
    let bounds = layout.bounds();
    let mut quads = Vec::new();
    if start.y == end.y {
        quads.push(Bounds::from_corners(
            start,
            Point::new(end.x, end.y + line_height),
        ));
    } else {
        quads.push(Bounds::from_corners(
            start,
            Point::new(bounds.right(), start.y + line_height),
        ));
        if end.y > start.y + line_height {
            quads.push(Bounds::from_corners(
                Point::new(bounds.left(), start.y + line_height),
                Point::new(bounds.right(), end.y),
            ));
        }
        quads.push(Bounds::from_corners(
            Point::new(bounds.left(), end.y),
            Point::new(end.x, end.y + line_height),
        ));
    }
    let color = token("primary", ColorTokens::default().primary).opacity(0.28);
    for bounds in quads {
        window.paint_quad(PaintQuad {
            bounds,
            background: color.into(),
            corner_radii: Corners::default(),
            border_widths: Edges::default(),
            border_color: transparent_black(),
            border_style: BorderStyle::default(),
        });
    }
}

fn copy_button(
    state: Entity<bool>,
    copied: bool,
    payload: String,
    foreground: Hsla,
    border: Hsla,
    muted: Hsla,
) -> AnyElement {
    Button::new("shell-failure-copy")
        .flex()
        .items_center()
        .justify_center()
        .h(rems(1.625))
        .px(rems(0.75))
        .border_1()
        .border_color(border)
        .text_size(rems(0.75))
        .line_height(relative(1.))
        .text_color(if copied { muted } else { foreground })
        .hover(|style| style.opacity(0.8))
        .on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(payload.clone()));
            state.update(cx, |copied, cx| {
                *copied = true;
                cx.notify();
            });
        })
        .child(SharedString::from(if copied {
            "Copied"
        } else {
            "Copy details"
        }))
        .into_any_element()
}

fn token(name: &str, fallback: Hsla) -> Hsla {
    crate::runtime::theme_tokens::token_color(name).unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
    use super::relative_error_paths;

    #[test]
    fn error_paths_inside_the_working_directory_are_relative() {
        let root = std::env::current_dir().expect("a working directory");
        let message = format!(
            "{}:12: unexpected token",
            root.join("src/main.js").display()
        );
        assert_eq!(
            relative_error_paths(&message),
            "src/main.js:12: unexpected token"
        );

        let external = "/opt/runtime/internal.js:3: host error";
        assert_eq!(relative_error_paths(external), external);
    }
}
