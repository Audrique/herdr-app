use super::text_view;

use crate::host::capability::is_openable_url;
use crate::materialize::MaterializeParts;
use crate::materialize::interaction::focus::warn_unhonoured_a11y;
use crate::materialize::operations::warn_without_surface;
use crate::quickjs::ShellRuntime;
use gpui::{
    AnyElement, App, AppContext as _, IntoElement, MouseButton, Refineable as _, SharedString,
    Styled,
};
use gpui_base::{TextView, TextViewSelection, TextViewStyle, Theme};
use std::rc::Rc;

#[inline(never)]
pub(super) fn view(
    runtime: &Rc<ShellRuntime>,
    spec: crate::view::spec::TextViewSpec,
    parts: Box<MaterializeParts>,
    cx: &mut App,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        ..
    } = *parts;
    let source_text = spec.text.clone();
    let mut view = match spec.format {
        crate::view::spec::TextViewFormat::Html => TextView::html(spec.id, spec.text),
        crate::view::spec::TextViewFormat::Markdown => TextView::markdown(spec.id, spec.text),
    }
    .style(TextViewStyle::from_theme(&Theme::global(cx)));
    if let Some(selectable) = behavior.selectable {
        view = view.selectable(selectable);
    }
    if let Some(scrollable) = behavior.text_scrollable {
        view = view.scrollable(scrollable);
    }
    if let Some(raw_html) = behavior.raw_html {
        view = view.markdown_raw_html(raw_html);
    }
    if behavior.markdown_images == Some(false) {
        view = view.plugin(text_view::ImageAltText);
    }
    // highlights and selection reports, in UTF-16 offsets of
    // the Markdown source, the way a script indexes its strings.
    for &(start, end, color) in &behavior.text_highlights {
        if let Some(range) = utf16_range_to_bytes(&source_text, start..end) {
            view = view.highlight_source_range(range, color);
        }
    }
    if let Some(callback) = behavior.on_selection_change {
        let runtime = Rc::downgrade(runtime);
        view = view.on_selection_change(move |selection, window, cx| {
            let value = selection.map_or(crate::HostValue::Null, |selection| {
                selection_value(&source_text, selection)
            });
            if let Some(runtime) = runtime.upgrade() {
                runtime.dispatch_host_event(callback, value, window, cx);
            }
        });
    }
    if let Some(callback) = behavior.on_link_click {
        // TextView requires a Send + Sync link handler. Keep the weak VM
        // reference on its owning GPUI app and capture only its entity handle.
        let owner = cx.new(|_| Rc::downgrade(runtime));
        view = view.on_link_click(move |url, _event, window, cx| {
            if let Some(runtime) = owner.read(cx).upgrade() {
                runtime.dispatch_host_event(
                    callback,
                    crate::HostValue::from(url.to_string()),
                    window,
                    cx,
                );
            }
        });
    } else {
        let policy = cx.new(|_| spec.policy.clone());
        view = view.on_link_click(move |url, event, _, cx| {
            // Preserve Base's activation behavior, but apply Shell's URL rules.
            let activate = match event {
                gpui::ClickEvent::Mouse(click) => {
                    matches!(click.up.button, MouseButton::Left | MouseButton::Middle)
                }
                gpui::ClickEvent::Keyboard(_) => true,
                gpui::ClickEvent::Touch(click) => !click.long_press,
            };
            if activate && is_openable_url(url) {
                policy.read(cx).open_url(url, cx);
            }
        });
    }
    Styled::style(&mut view).refine(&refinement);
    text_view::with_policy(view, spec.policy).into_any_element()
}

#[inline(never)]
pub(super) fn run(value: String, parts: Box<MaterializeParts>) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    // A text run, not a `div` holding one. GPUI implements
    // `IntoElement` for a string, so `div().child("x")` is one element
    // with text in it — and a string only ever reaches here as a child,
    // because that is the only way to write text now. Wrapping it would
    // put a second box inside every label, which is a layout the script
    // did not ask for.
    //
    // Nothing can be hung on it: it has no identity and no
    // interactivity, so a role or a tab stop belongs on the element
    // holding it.
    warn_unhonoured_a11y(&behavior, "text", &[]);
    warn_without_surface("text", &refinement, &states, &children);
    SharedString::from(value).into_any_element()
}

/// `range`, UTF-16 offsets into `text`, as byte offsets; `None` when
/// it runs past the end. An offset inside a surrogate pair moves to the end
/// of its character.
fn utf16_range_to_bytes(
    text: &str,
    range: std::ops::Range<usize>,
) -> Option<std::ops::Range<usize>> {
    let mut start = None;
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if start.is_none() && units >= range.start {
            start = Some(byte);
        }
        if units >= range.end {
            return Some(start?..byte);
        }
        units += ch.len_utf16();
    }
    (units >= range.end).then(|| start.unwrap_or(text.len())..text.len())
}

fn selection_value(source: &str, selection: &TextViewSelection) -> crate::HostValue {
    use crate::HostValue::{Number, Object, Str};
    let utf16 =
        |byte: usize| Number(source.get(..byte).map_or(0, |s| s.encode_utf16().count()) as f64);
    let mut fields = vec![("text".to_string(), Str(selection.text.clone()))];
    if let Some(range) = &selection.source_range {
        fields.push((
            "range".into(),
            Object(vec![
                ("start".into(), utf16(range.start)),
                ("end".into(), utf16(range.end)),
            ]),
        ));
    }
    if let Some(position) = selection.position {
        fields.push((
            "position".into(),
            Object(vec![
                ("x".into(), Number(f32::from(position.x) as f64)),
                ("y".into(), Number(f32::from(position.y) as f64)),
            ]),
        ));
    }
    Object(fields)
}
