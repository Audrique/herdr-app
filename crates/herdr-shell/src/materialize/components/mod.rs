mod collections;
mod controls;
mod feedback;
mod fields;
mod flex;
mod layout;
mod media;
mod registered;
mod text;
mod text_view;

use crate::materialize::interaction::warn_unhonoured_input;
use crate::materialize::{MaterializeParts, RenderNode};
use crate::view::spec::Component;
use gpui::{AnyElement, App, IntoElement, Window, div};
use gpui_base::{h_flex, v_flex};

// This is recursive through typed children. Box the resolved values and keep
// large component builders in separate frames on unoptimized 2 MiB test stacks.
#[inline(never)]
pub(super) fn materialize_component(
    source: RenderNode<'_>,
    component: Component,
    parts: Box<MaterializeParts>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let RenderNode {
        runtime,
        node,
        id,
        inherited,
        ..
    } = source;
    // A missing indicator leaves the slider without pointer geometry.
    if let Component::Slider(handle) = &component {
        controls::slider::warn_without_indicator(source.arena, id, *handle);
    }

    feedback::tooltip::warn_unhonoured_tooltip(&component, &parts.behavior);
    warn_unhonoured_input(&component, &parts.behavior);

    match component {
        Component::Registered(spec) => registered::build(source, spec, parts, window, cx),
        Component::ChildView(child) => child.view().clone().into_any_element(),
        Component::Div => flex::build(runtime, id, div(), parts, window, cx),
        Component::HFlex => flex::build(runtime, id, h_flex(), parts, window, cx),
        Component::VFlex => flex::build(runtime, id, v_flex(), parts, window, cx),
        Component::Module(spec) => module_view(spec, parts, window, cx),
        Component::TextView(spec) => text::view(runtime, spec, parts, cx),
        Component::Text(value) => text::run(value, parts),
        Component::Button(id) => controls::button(runtime, id, parts, window),
        Component::Link(id) => controls::link(runtime, id, parts),
        Component::Checkbox(id) => controls::checkbox(runtime, id, parts),
        Component::Switch(id) => controls::switch(runtime, id, parts),
        Component::Tabs(id) => layout::tabs::tab_list(runtime, id, parts),
        Component::Tab(id) => layout::tabs::tab(runtime, id, parts),
        Component::Progress(id) => feedback::progress::progress(id, parts),
        Component::ProgressTrack => feedback::progress::progress_track(parts),
        Component::ProgressIndicator => feedback::progress::progress_indicator(parts),
        Component::FpsMonitor => feedback::fps::fps_monitor(parts, window, cx),
        Component::Radio(id) => controls::radio::radio(runtime, id, parts),
        Component::Toggle(id) => controls::toggle::toggle(runtime, id, parts),
        Component::RadioGroup(id) => controls::group::radio_group(id, parts),
        Component::ToggleGroup(id) => controls::group::toggle_group(id, parts),
        Component::Pagination(id) => collections::pagination::pagination(&id, parts),
        Component::Scrollbar(id) => collections::scrollbar::scrollbar(id, parts, window, cx),
        Component::Table(id) => collections::table::table(runtime, id, parts),
        Component::TableHeader(id) => collections::table::table_header(runtime, id, parts),
        Component::TableBody(id) => collections::table::table_body(runtime, id, parts),
        Component::TableRow(id, row_index) => {
            collections::table::table_row(runtime, id, row_index, parts)
        }
        Component::TableHead(id, column_index) => {
            collections::table::table_head(runtime, id, column_index, parts)
        }
        Component::TableCell(id, column_index) => {
            collections::table::table_cell(runtime, id, column_index, parts)
        }
        Component::TableCaption(id) => collections::table::table_caption(runtime, id, parts),
        Component::Resizable(id, axis) => {
            layout::resizable::panel_group(source, id, axis, parts, window, cx)
        }
        Component::ResizablePanel => layout::resizable::orphan_panel(parts),
        Component::Slider(handle) => controls::slider::slider(runtime, handle, parts),
        Component::SliderTrack(handle) => controls::slider::slider_track(runtime, handle, parts),
        Component::SliderIndicator(handle) => {
            controls::slider::slider_indicator(runtime, handle, parts, cx)
        }
        Component::SliderThumb(handle) => {
            controls::slider::slider_thumb(runtime, handle, parts, cx)
        }
        Component::Collapsible => layout::collapsible::collapsible(parts),
        Component::Popover(id) => feedback::popover::popover(runtime, id, parts),
        Component::HoverCard(id) => feedback::popover::hover_card(runtime, id, parts),
        Component::Popup(id) => feedback::popover::popup(runtime, id, parts),
        Component::Select(id) => fields::select::select(runtime, id, parts),
        Component::Combobox(id) => fields::select::combobox(runtime, id, parts),
        Component::DatePicker(id, focus) => fields::select::date_picker(runtime, id, focus, parts),
        Component::Svg(path) => media::svg(path, inherited, parts),
        Component::Image(path) => media::image(path, id, parts),
        Component::Path {
            fill,
            background,
            stroke_width,
        } => media::path(node, fill, background, stroke_width, parts),
        Component::Accordion(id) => layout::accordion::accordion(&id, parts),
        Component::AccordionItem => layout::accordion::accordion_item(source, parts, window, cx),
        Component::AccordionHeader => {
            layout::accordion::orphan("AccordionHeader", "an AccordionItem's `header` slot")
        }
        Component::AccordionPanel => {
            layout::accordion::orphan("AccordionPanel", "an AccordionItem's `panel` slot")
        }
        Component::AccordionTrigger(_) => {
            layout::accordion::orphan("AccordionTrigger", "an AccordionHeader.new(trigger) call")
        }
        Component::Avatar => feedback::avatar::avatar(source, parts, window, cx),
        Component::AvatarImage(_) => feedback::avatar::orphan("AvatarImage"),
        Component::AvatarFallback => feedback::avatar::orphan("AvatarFallback"),
        Component::DockArea(handle) => layout::dock::dock_area(runtime, handle, parts),
        Component::DockContent => layout::dock::dock_content(parts),
        Component::VirtualList(spec) => {
            collections::virtual_list::virtual_list(runtime, &spec, parts, window, cx)
        }
        Component::List(spec) => collections::list::list(runtime, &spec, parts, window, cx),
        Component::Input(handle) => fields::input(runtime, handle, parts),
        Component::OtpInput(handle) => {
            fields::otp_input::otp_input(runtime, handle, parts, window, cx)
        }
        Component::Textarea(handle) => fields::textarea::textarea(runtime, handle, parts),
        Component::Editor(handle) => fields::editor::editor(runtime, handle, parts, cx),
        Component::NumberInput(handle) => {
            fields::number_input::number_input(source, handle, parts, window, cx)
        }
    }
}

#[inline(never)]
fn module_view(
    spec: crate::view::spec::ModuleComponentSpec,
    parts: Box<MaterializeParts>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let MaterializeParts { children, .. } = *parts;
    let registry = spec.policy.modules();
    let component = registry
        .get(&spec.module)
        .and_then(|module| module.resolve_component(&spec.component));
    let Ok(component) = component else {
        tracing::warn!(
            "component `{}.{}` was revoked before materialization",
            spec.module,
            spec.component
        );
        return div().into_any_element();
    };
    component.build(
        crate::ComponentArgs {
            id: &spec.id,
            props: &spec.props,
            children: children.into_vec(),
        },
        window,
        cx,
    )
}
