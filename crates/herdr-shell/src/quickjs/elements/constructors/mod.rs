use crate::quickjs::elements::lists::{list_constructor, virtual_list_constructor};
use crate::quickjs::modules::host as host_modules;
use crate::quickjs::{ShellRuntime, upgrade};
use crate::view::spec::{Component, SpecId};
use rquickjs::function::Func;
use rquickjs::{Array, Ctx, Exception, Object, Result as JsResult};
use std::rc::Weak;

mod path;

type Constructor = fn() -> Component;
type TextConstructor = fn(String) -> Component;
type IndexedConstructor = fn(String, usize) -> Component;

const ELEMENTS: &[(&str, Constructor)] = &[
    ("__div", || Component::Div),
    ("__h_flex", || Component::HFlex),
    ("__v_flex", || Component::VFlex),
    ("__accordion_item", || Component::AccordionItem),
    ("__accordion_header", || Component::AccordionHeader),
    ("__accordion_panel", || Component::AccordionPanel),
    ("__avatar", || Component::Avatar),
    ("__avatar_fallback", || Component::AvatarFallback),
    ("__progress_track", || Component::ProgressTrack),
    ("__progress_indicator", || Component::ProgressIndicator),
    ("__fps_monitor", || Component::FpsMonitor),
    ("__resizable_panel", || Component::ResizablePanel),
    ("__collapsible", || Component::Collapsible),
];

const LABELED: &[(&str, TextConstructor)] = &[
    ("__text", Component::Text),
    ("__svg", Component::Svg),
    ("__image", Component::Image),
    ("__accordion", Component::Accordion),
    ("__accordion_trigger", Component::AccordionTrigger),
    ("__pagination", Component::Pagination),
    ("__avatar_image", Component::AvatarImage),
    ("__button", Component::Button),
    ("__link", Component::Link),
    ("__checkbox", Component::Checkbox),
    ("__switch", Component::Switch),
    ("__scrollbar", Component::Scrollbar),
    ("__tabs", Component::Tabs),
    ("__tab", Component::Tab),
    ("__progress", Component::Progress),
    ("__radio", Component::Radio),
    ("__toggle", Component::Toggle),
    ("__radio_group", Component::RadioGroup),
    ("__toggle_group", Component::ToggleGroup),
    ("__table", Component::Table),
    ("__table_header", Component::TableHeader),
    ("__table_body", Component::TableBody),
    ("__table_caption", Component::TableCaption),
    ("__h_resizable", |id| {
        Component::Resizable(id, gpui::Axis::Horizontal)
    }),
    ("__v_resizable", |id| {
        Component::Resizable(id, gpui::Axis::Vertical)
    }),
    ("__popover", Component::Popover),
    ("__hover_card", Component::HoverCard),
    ("__popup", Component::Popup),
    ("__select", Component::Select),
    ("__combobox", Component::Combobox),
];

const INDEXED: &[(&str, IndexedConstructor)] = &[
    ("__table_row", Component::TableRow),
    ("__table_head", Component::TableHead),
    ("__table_cell", Component::TableCell),
];

pub(in crate::quickjs) fn install(
    globals: &Object<'_>,
    runtime: &Weak<ShellRuntime>,
) -> JsResult<()> {
    for &(name, build) in ELEMENTS {
        constructor(globals, name, runtime.clone(), build)?;
    }
    for &(name, build) in LABELED {
        text_constructor(globals, name, runtime.clone(), build)?;
    }
    for &(name, build) in INDEXED {
        indexed_constructor(globals, name, runtime.clone(), build)?;
    }
    virtual_list_constructor(
        globals,
        "__v_virtual_list",
        runtime.clone(),
        gpui::Axis::Vertical,
    )?;
    virtual_list_constructor(
        globals,
        "__h_virtual_list",
        runtime.clone(),
        gpui::Axis::Horizontal,
    )?;
    list_constructor(
        globals,
        "__list",
        runtime.clone(),
        crate::view::spec::ListKind::Measured,
    )?;
    list_constructor(
        globals,
        "__uniform_list",
        runtime.clone(),
        crate::view::spec::ListKind::Uniform,
    )?;
    globals.set("__pagination_items", Func::from(pagination_items))?;
    path::install(globals, runtime)?;
    bind_module_component(globals, runtime)?;
    bind_text_view(globals, runtime)?;
    bind_date_picker(globals, runtime)?;

    Ok(())
}
fn constructor(
    globals: &Object<'_>,
    name: &str,
    runtime: Weak<ShellRuntime>,
    build: Constructor,
) -> JsResult<()> {
    globals.set(
        name,
        Func::from(move |ctx: Ctx<'_>| -> JsResult<SpecId> {
            Ok(upgrade(&runtime, &ctx)?.push_node(build()))
        }),
    )
}

fn text_constructor(
    globals: &Object<'_>,
    name: &str,
    runtime: Weak<ShellRuntime>,
    build: TextConstructor,
) -> JsResult<()> {
    globals.set(
        name,
        Func::from(move |ctx: Ctx<'_>, value: String| -> JsResult<SpecId> {
            Ok(upgrade(&runtime, &ctx)?.push_node(build(value)))
        }),
    )
}

// The prelude validates one-based accessibility indices before conversion.
fn indexed_constructor(
    globals: &Object<'_>,
    name: &str,
    runtime: Weak<ShellRuntime>,
    build: IndexedConstructor,
) -> JsResult<()> {
    globals.set(
        name,
        Func::from(
            move |ctx: Ctx<'_>, value: String, index: usize| -> JsResult<SpecId> {
                Ok(upgrade(&runtime, &ctx)?.push_node(build(value, index)))
            },
        ),
    )
}

fn pagination_items<'js>(
    ctx: Ctx<'js>,
    current_page: f64,
    total_pages: f64,
    visible_pages: f64,
) -> JsResult<Array<'js>> {
    let clamp = |value: f64| -> JsResult<usize> {
        if !value.is_finite() || value < 0.0 {
            return Err(Exception::throw_type(
                &ctx,
                "pagination_items(current_page, total_pages, visible_pages?) expects \
                 non-negative numbers",
            ));
        }
        Ok(value as usize)
    };
    let items = gpui_base::PaginationState::new(clamp(current_page)?, clamp(total_pages)?)
        .visible_pages(clamp(visible_pages)?)
        .items();

    let out = Array::new(ctx.clone())?;
    for (index, item) in items.into_iter().enumerate() {
        let object = Object::new(ctx.clone())?;
        match item {
            gpui_base::PaginationItem::Page(page) => object.set("page", page as u32)?,
            // Base's range is half-open; a script showing "pages 4–8" wants
            // the last page the gap covers, not the one after it.
            gpui_base::PaginationItem::Ellipsis(range) => {
                let bounds = Array::new(ctx.clone())?;
                bounds.set(0, range.start as u32)?;
                bounds.set(1, range.end.saturating_sub(1) as u32)?;
                object.set("ellipsis", bounds)?;
            }
        }
        out.set(index, object)?;
    }
    Ok(out)
}

fn bind_module_component(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    let component_runtime = runtime.clone();
    globals.set(
        "__component",
        Func::from(
            move |ctx: Ctx<'_>,
                  module: String,
                  name: String,
                  id: String,
                  props: host_modules::Argument|
                  -> JsResult<SpecId> {
                let props = props.0;
                if id.is_empty() {
                    return Err(Exception::throw_type(
                        &ctx,
                        "a component needs a non-empty string id",
                    ));
                }
                let registry = crate::host::modules::modules();
                registry
                    .get(&module)
                    .and_then(|found| found.resolve_component(&name))
                    .map_err(|error| Exception::throw_message(&ctx, error.message()))?;
                Ok(
                    upgrade(&component_runtime, &ctx)?.push_node(Component::Module(
                        crate::view::spec::ModuleComponentSpec {
                            module: module.into(),
                            component: name.into(),
                            id: id.into(),
                            props,
                            policy: crate::runtime::scope::policy(),
                        },
                    )),
                )
            },
        ),
    )?;

    Ok(())
}

fn bind_text_view(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    let text_view_runtime = runtime.clone();
    globals.set(
        "__text_view",
        Func::from(
            move |ctx: Ctx<'_>, id: String, text: String, format: String| -> JsResult<SpecId> {
                let format = match format.as_str() {
                    "html" => crate::view::spec::TextViewFormat::Html,
                    "markdown" => crate::view::spec::TextViewFormat::Markdown,
                    _ => {
                        return Err(Exception::throw_type(
                            &ctx,
                            "TextView format must be html or markdown",
                        ));
                    }
                };
                Ok(
                    upgrade(&text_view_runtime, &ctx)?.push_node(Component::TextView(
                        crate::view::spec::TextViewSpec {
                            id: id.into(),
                            text: text.into(),
                            format,
                            policy: crate::runtime::scope::policy(),
                        },
                    )),
                )
            },
        ),
    )?;

    Ok(())
}

fn bind_date_picker(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    let date_picker_runtime = runtime.clone();
    globals.set(
        "__date_picker",
        Func::from(
            move |ctx: Ctx<'_>,
                  id: String,
                  handle: crate::runtime::entities::EntityHandle|
                  -> JsResult<SpecId> {
                let store = upgrade(&date_picker_runtime, &ctx)?;
                if store.entities().focus(handle).is_none() {
                    return Err(Exception::throw_type(
                        &ctx,
                        "the focus handle given to DatePicker.new(id, focus_handle) has \
                     been released; a date picker takes the keyboard through that \
                     handle, so it needs a live one",
                    ));
                }
                Ok(store.push_node(Component::DatePicker(id, handle)))
            },
        ),
    )?;

    Ok(())
}
