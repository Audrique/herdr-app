use crate::quickjs::elements::constructors::pagination_items;
use crate::quickjs::execution::context::async_context_object;

pub(in crate::quickjs) mod dock;
pub(in crate::quickjs) mod entities;
pub(crate) mod host;
pub(in crate::quickjs) mod overlay;
pub(crate) mod sandbox;
pub(in crate::quickjs) mod theme;
pub(in crate::quickjs) mod window;
use crate::materialize::style;
use crate::quickjs::components::data::{DataResult, PlainDataArguments, state_operation_error};
use crate::quickjs::elements::arguments::{Arguments, StyleArgument};
use crate::quickjs::elements::constructors::{constructor, indexed_constructor, text_constructor};
use crate::quickjs::elements::dispatch::unknown_method;
use crate::quickjs::elements::lists::{list_constructor, virtual_list_constructor};
use crate::quickjs::elements::templates::{instantiate_template_binding, template_owner_binding};
use crate::quickjs::execution::tasks;
use crate::quickjs::modules::{host as host_modules, standard};
use crate::quickjs::views::nested::Mutation;
use crate::quickjs::views::refuse_nested_view_mutation;
use crate::quickjs::{NestedViewClass, NestedViewProps, ShellRuntime, prelude, upgrade};
use crate::runtime::scope;
use crate::runtime::scope::ScopePhase;
use crate::view::spec::{ChildViewSpec, Component, SpecId, SpecOp};
use anyhow::Result;
use rquickjs::function::{Func, Opt};
use rquickjs::{Array, Ctx, Exception, Object, Result as JsResult};
use std::rc::Rc;

impl ShellRuntime {
    pub(in crate::quickjs) fn install_globals(self: &Rc<Self>) -> Result<()> {
        let runtime = Rc::downgrade(self);
        self.with_js(move |ctx| {
            let globals = ctx.globals();

            // Two tables rather than one list of names: the prelude binds a
            // different prototype method over each, and both close over the
            // index that identifies the style, so that recording one never
            // puts its name on the wire.
            let nullary = rquickjs::Array::new(ctx.clone())?;
            let nullary_indexes = rquickjs::Array::new(ctx.clone())?;
            for (position, (name, index)) in style::nullary_styles().into_iter().enumerate() {
                nullary.set(position, name)?;
                nullary_indexes.set(position, index)?;
            }
            globals.set("__nullaryStyles", nullary)?;
            globals.set("__nullaryStyleIndexes", nullary_indexes)?;

            let parametric = rquickjs::Array::new(ctx.clone())?;
            for (index, name) in style::param_styles().enumerate() {
                parametric.set(index, name)?;
            }
            globals.set("__paramStyles", parametric)?;

            let behaviors = rquickjs::Array::new(ctx.clone())?;
            let mut behavior_count = 0;
            for (index, name) in [
                "on_click",
                "on_link_click",
                "on_selection_change",
                "on_mouse_move",
                "on_window_mouse_move",
                "on_hover",
                "on_key_down",
                "on_key_up",
                "on_modifiers_changed",
                "on_mouse_down",
                "on_mouse_up",
                "on_window_mouse_up",
                "on_mouse_down_out",
                "on_drop",
                "on_scroll_wheel",
                "on_pinch",
                "on_action",
                "key_context",
                "aria_level",
                "keep_mounted",
                "on_item_click",
                "on_item_secondary_click",
                "on_change",
                "token",
                "on_token_click",
                "on_token_hover",
                "on_open_change",
                "on_confirm",
                "on_dismiss",
                "on_step",
                "disabled",
                "selectable",
                "highlight_range",
                "scrollable",
                "raw_html",
                "selected",
                "checked",
                "accessibility_label",
                "tooltip",
                "role",
                "aria_selected",
                "aria_active_descendant",
                "tab_index",
                "tab_stop",
                "href",
                "id",
                "overflow_scroll",
                "overflow_x_scroll",
                "overflow_y_scroll",
                "overflow_scrollbar",
                "overflow_x_scrollbar",
                "overflow_y_scrollbar",
                "viewport_from_layout",
                "controls_right",
                "on_resize",
                "on_size_change",
                "set_position",
                "pressed",
                "start",
                "value",
                "indeterminate",
                "row_count",
                "column_count",
                "open",
                "default_open",
                "overlay_closable",
                "with_item_to_measure_index",
            ]
            .into_iter()
            .enumerate()
            {
                behaviors.set(index, name)?;
                behavior_count = index + 1;
            }
            for descriptor in self.components.descriptors() {
                for method in descriptor.methods() {
                    behaviors.set(behavior_count, method.name())?;
                    behavior_count += 1;
                }
            }
            globals.set("__behaviorNames", behaviors)?;

            constructor(&globals, "__div", runtime.clone(), || Component::Div)?;
            constructor(&globals, "__h_flex", runtime.clone(), || Component::HFlex)?;
            constructor(&globals, "__v_flex", runtime.clone(), || Component::VFlex)?;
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
            text_constructor(&globals, "__text", runtime.clone(), Component::Text)?;
            let text_view_runtime = runtime.clone();
            globals.set(
                "__text_view",
                Func::from(
                    move |ctx: Ctx<'_>,
                          id: String,
                          text: String,
                          format: String|
                          -> JsResult<SpecId> {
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
            text_constructor(&globals, "__svg", runtime.clone(), Component::Svg)?;
            text_constructor(&globals, "__image", runtime.clone(), Component::Image)?;
            text_constructor(
                &globals,
                "__accordion",
                runtime.clone(),
                Component::Accordion,
            )?;
            constructor(&globals, "__accordion_item", runtime.clone(), || {
                Component::AccordionItem
            })?;
            constructor(&globals, "__accordion_header", runtime.clone(), || {
                Component::AccordionHeader
            })?;
            constructor(&globals, "__accordion_panel", runtime.clone(), || {
                Component::AccordionPanel
            })?;
            text_constructor(
                &globals,
                "__accordion_trigger",
                runtime.clone(),
                Component::AccordionTrigger,
            )?;
            text_constructor(
                &globals,
                "__pagination",
                runtime.clone(),
                Component::Pagination,
            )?;
            globals.set("__pagination_items", Func::from(pagination_items))?;
            constructor(&globals, "__avatar", runtime.clone(), || Component::Avatar)?;
            text_constructor(
                &globals,
                "__avatar_image",
                runtime.clone(),
                Component::AvatarImage,
            )?;
            constructor(&globals, "__avatar_fallback", runtime.clone(), || {
                Component::AvatarFallback
            })?;
            let path_runtime = runtime.clone();
            globals.set(
                "__path",
                Func::from(
                    move |ctx: Ctx<'_>,
                          fill: bool,
                          kind: String,
                          values: Array<'_>,
                          opacity: f64,
                          color_space: String,
                          width: f64|
                          -> JsResult<SpecId> {
                        if !width.is_finite() || width < 0.0 {
                            return Err(Exception::throw_type(
                                &ctx,
                                "path stroke width must be finite and non-negative",
                            ));
                        }
                        if !opacity.is_finite() || opacity < 0.0 {
                            return Err(Exception::throw_type(
                                &ctx,
                                "path background opacity must be finite and non-negative",
                            ));
                        }
                        let value_count =
                            crate::quickjs::modules::host::bridge_array_len(&ctx, &values)?;
                        let mut value_strings = Vec::new();
                        value_strings.try_reserve_exact(value_count).map_err(|_| {
                            Exception::throw_range(&ctx, "path background values are too large")
                        })?;
                        for index in 0..value_count {
                            value_strings.push(values.get::<String>(index)?);
                        }
                        let number = |index: usize, name: &str| -> JsResult<f32> {
                            value_strings
                                .get(index)
                                .and_then(|value| value.parse::<f32>().ok())
                                .filter(|value| value.is_finite())
                                .ok_or_else(|| Exception::throw_type(&ctx, name))
                        };
                        let text = |index: usize, name: &str| -> JsResult<String> {
                            value_strings
                                .get(index)
                                .cloned()
                                .ok_or_else(|| Exception::throw_type(&ctx, name))
                        };
                        let kind = match kind.as_str() {
                            "solid" => crate::view::spec::BackgroundKind::Solid {
                                color: text(0, "solid background needs a color")?,
                            },
                            "linear-gradient" => {
                                crate::view::spec::BackgroundKind::LinearGradient {
                                    angle: number(0, "gradient angle must be finite")?,
                                    from: (
                                        text(1, "gradient needs a from color")?,
                                        number(2, "gradient from percentage must be finite")?,
                                    ),
                                    to: (
                                        text(3, "gradient needs a to color")?,
                                        number(4, "gradient to percentage must be finite")?,
                                    ),
                                    color_space,
                                }
                            }
                            "pattern-slash" => crate::view::spec::BackgroundKind::PatternSlash {
                                color: text(0, "slash pattern needs a color")?,
                                width: number(1, "slash pattern width must be finite")?,
                                interval: number(2, "slash pattern interval must be finite")?,
                            },
                            "checkerboard" => crate::view::spec::BackgroundKind::Checkerboard {
                                color: text(0, "checkerboard needs a color")?,
                                size: number(1, "checkerboard size must be finite")?,
                            },
                            _ => {
                                return Err(Exception::throw_type(&ctx, "unknown Background kind"));
                            }
                        };
                        Ok(upgrade(&path_runtime, &ctx)?.push_node(Component::Path {
                            fill,
                            background: crate::view::spec::BackgroundSpec {
                                kind,
                                opacity: opacity as f32,
                            },
                            stroke_width: width as f32,
                        }))
                    },
                ),
            )?;
            text_constructor(&globals, "__button", runtime.clone(), Component::Button)?;
            text_constructor(&globals, "__link", runtime.clone(), Component::Link)?;
            text_constructor(&globals, "__checkbox", runtime.clone(), Component::Checkbox)?;
            text_constructor(&globals, "__switch", runtime.clone(), Component::Switch)?;
            text_constructor(
                &globals,
                "__scrollbar",
                runtime.clone(),
                Component::Scrollbar,
            )?;
            text_constructor(&globals, "__tabs", runtime.clone(), Component::Tabs)?;
            text_constructor(&globals, "__tab", runtime.clone(), Component::Tab)?;
            text_constructor(&globals, "__progress", runtime.clone(), Component::Progress)?;
            constructor(&globals, "__progress_track", runtime.clone(), || {
                Component::ProgressTrack
            })?;
            constructor(&globals, "__progress_indicator", runtime.clone(), || {
                Component::ProgressIndicator
            })?;
            constructor(&globals, "__fps_monitor", runtime.clone(), || {
                Component::FpsMonitor
            })?;
            text_constructor(&globals, "__radio", runtime.clone(), Component::Radio)?;
            text_constructor(&globals, "__toggle", runtime.clone(), Component::Toggle)?;
            text_constructor(
                &globals,
                "__radio_group",
                runtime.clone(),
                Component::RadioGroup,
            )?;
            text_constructor(
                &globals,
                "__toggle_group",
                runtime.clone(),
                Component::ToggleGroup,
            )?;
            text_constructor(&globals, "__table", runtime.clone(), Component::Table)?;
            text_constructor(
                &globals,
                "__table_header",
                runtime.clone(),
                Component::TableHeader,
            )?;
            text_constructor(
                &globals,
                "__table_body",
                runtime.clone(),
                Component::TableBody,
            )?;
            text_constructor(
                &globals,
                "__table_caption",
                runtime.clone(),
                Component::TableCaption,
            )?;
            indexed_constructor(
                &globals,
                "__table_row",
                runtime.clone(),
                Component::TableRow,
            )?;
            indexed_constructor(
                &globals,
                "__table_head",
                runtime.clone(),
                Component::TableHead,
            )?;
            indexed_constructor(
                &globals,
                "__table_cell",
                runtime.clone(),
                Component::TableCell,
            )?;
            // The axis comes from the constructor, so each one is a closure
            // over the variant rather than a second builder method.
            text_constructor(&globals, "__h_resizable", runtime.clone(), |id| {
                Component::Resizable(id, gpui::Axis::Horizontal)
            })?;
            text_constructor(&globals, "__v_resizable", runtime.clone(), |id| {
                Component::Resizable(id, gpui::Axis::Vertical)
            })?;
            constructor(&globals, "__resizable_panel", runtime.clone(), || {
                Component::ResizablePanel
            })?;
            constructor(&globals, "__collapsible", runtime.clone(), || {
                Component::Collapsible
            })?;
            text_constructor(&globals, "__popover", runtime.clone(), Component::Popover)?;
            text_constructor(
                &globals,
                "__hover_card",
                runtime.clone(),
                Component::HoverCard,
            )?;
            virtual_list_constructor(
                &globals,
                "__v_virtual_list",
                runtime.clone(),
                gpui::Axis::Vertical,
            )?;
            virtual_list_constructor(
                &globals,
                "__h_virtual_list",
                runtime.clone(),
                gpui::Axis::Horizontal,
            )?;
            list_constructor(
                &globals,
                "__list",
                runtime.clone(),
                crate::view::spec::ListKind::Measured,
            )?;
            list_constructor(
                &globals,
                "__uniform_list",
                runtime.clone(),
                crate::view::spec::ListKind::Uniform,
            )?;
            text_constructor(&globals, "__popup", runtime.clone(), Component::Popup)?;
            text_constructor(&globals, "__select", runtime.clone(), Component::Select)?;
            text_constructor(&globals, "__combobox", runtime.clone(), Component::Combobox)?;

            // The one constructor that takes retained state as well as an id.
            // Base's `DatePicker::new` requires the focus handle, so a picker
            // whose handle has already been released is refused where it was
            // written rather than rendered as an unreachable trigger.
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

            let create_view = runtime.clone();
            globals.set(
                "__view_new",
                Func::from(
                    move |ctx: Ctx<'_>, class: NestedViewClass, props: NestedViewProps| {
                        refuse_nested_view_mutation(&ctx, "cx.new(Class, props)", "create")?;
                        let runtime = upgrade(&create_view, &ctx)?;
                        runtime.queue_nested_view_creation(&ctx, class.0, props.0)
                    },
                ),
            )?;

            let update_view = runtime.clone();
            globals.set(
                "__view_set_props",
                Func::from(move |ctx: Ctx<'_>, token: u32, props: NestedViewProps| {
                    refuse_nested_view_mutation(&ctx, "entity.set_props(props)", "update")?;
                    let runtime = upgrade(&update_view, &ctx)?;
                    runtime
                        .queue_nested_mutation(&ctx, token, Mutation::Update(props.0))
                        .map(|_| ())
                }),
            )?;

            let release_view = runtime.clone();
            globals.set(
                "__view_release",
                Func::from(move |ctx: Ctx<'_>, token: u32| -> JsResult<bool> {
                    refuse_nested_view_mutation(&ctx, "entity.release()", "release")?;
                    let runtime = upgrade(&release_view, &ctx)?;
                    runtime.queue_nested_mutation(&ctx, token, Mutation::Release)
                }),
            )?;

            let mount_view = runtime.clone();
            globals.set(
                "__child_view",
                Func::from(move |ctx: Ctx<'_>, token: u32| -> JsResult<SpecId> {
                    let runtime = upgrade(&mount_view, &ctx)?;
                    let handle = runtime.nested_view_for_mount(token).ok_or_else(|| {
                        Exception::throw_type(
                            &ctx,
                            "this Entity has been released and can no longer be mounted",
                        )
                    })?;
                    // Resolve and clone before borrowing the arena. The
                    // snapshot keeps this entity alive after handle release.
                    let view = { runtime.entities().view(handle) }.ok_or_else(|| {
                        Exception::throw_type(
                            &ctx,
                            "this Entity has been released and can no longer be mounted",
                        )
                    })?;
                    runtime
                        .arena
                        .borrow_mut()
                        .push_child_view(ChildViewSpec::new(handle, view))
                        .map_err(|error| Exception::throw_type(&ctx, &error.to_string()))
                }),
            )?;

            let state_runtime = runtime.clone();
            globals.set(
                "__state",
                Func::from(
                    move |ctx: Ctx<'_>, id: u32, name: String| -> JsResult<SpecId> {
                        upgrade(&state_runtime, &ctx)?.begin_state(&ctx, id, &name)
                    },
                ),
            )?;

            globals.set(
                "__unknown",
                Func::from(|ctx: Ctx<'_>, name: String| -> JsResult<()> {
                    Err(Exception::throw_type(&ctx, &unknown_method(&name)))
                }),
            )?;

            // A `cx` for code the host is not calling with one in hand: the
            // `View` constructor, and `init` through it. Ambient, so it works
            // wherever a call is running and says so where none is.
            globals.set("__async_cx", Func::from(async_context_object))?;

            let attach_runtime = runtime.clone();
            globals.set(
                "__attach",
                Func::from(move |ctx: Ctx<'_>, id: u32, child: u32| -> JsResult<()> {
                    upgrade(&attach_runtime, &ctx)?.attach(&ctx, id, child)
                }),
            )?;

            let nullary_style_runtime = runtime.clone();
            globals.set(
                "__applyNullaryStyle",
                Func::from(move |ctx: Ctx<'_>, id: u32, index: u16| -> JsResult<()> {
                    let runtime = upgrade(&nullary_style_runtime, &ctx)?;
                    runtime.push_op_checked(&ctx, runtime.push_op(id, SpecOp::NullaryStyle(index)))
                }),
            )?;

            let param_style_runtime = runtime.clone();
            globals.set(
                "__applyParamStyle",
                Func::from(
                    move |ctx: Ctx<'_>, id: u32, index: usize, value: Opt<StyleArgument>| {
                        let runtime = upgrade(&param_style_runtime, &ctx)?;
                        runtime.apply_param_style(&ctx, id, index, value.0)
                    },
                ),
            )?;

            let apply_runtime = runtime.clone();
            globals.set(
                "__apply",
                Func::from(
                    move |ctx: Ctx<'_>, id: u32, name: String, args: Arguments| {
                        let runtime = upgrade(&apply_runtime, &ctx)?;
                        runtime.apply(&ctx, id, &name, args)
                    },
                ),
            )?;

            // Templates. `begin` swaps the description being recorded for a
            // fresh one so the body's ids start at zero, `end` takes it back
            // out, and `abort` puts the interrupted one back when the body
            // threw. Three calls rather than one because the body runs in
            // JavaScript between them.
            globals.set(
                "__template_owner",
                Func::from(template_owner_binding(runtime.clone())),
            )?;
            let end_runtime = runtime.clone();
            globals.set(
                "__template_end",
                Func::from(move |ctx: Ctx<'_>, root: Option<SpecId>| {
                    upgrade(&end_runtime, &ctx)?.end_template(&ctx, root)
                }),
            )?;
            let abort_runtime = runtime.clone();
            globals.set(
                "__template_abort",
                Func::from(move |ctx: Ctx<'_>| {
                    upgrade(&abort_runtime, &ctx)?.abort_template();
                    JsResult::Ok(())
                }),
            )?;
            let instantiate_runtime = runtime.clone();
            globals.set(
                "__template_instantiate",
                Func::from(instantiate_template_binding(instantiate_runtime)),
            )?;
            let text_slot_runtime = runtime.clone();
            globals.set(
                "__text_slot",
                Func::from(move |ctx: Ctx<'_>, argument: u16| {
                    upgrade(&text_slot_runtime, &ctx)?.text_slot(&ctx, argument)
                }),
            )?;

            // Test-only probes for `tests::benchmark`. Each one accepts a
            // prefix of `__apply`'s signature and does nothing with it, so the
            // difference between two of them is the cost of converting the one
            // argument that was added — and the difference between the last one
            // and `__apply` is everything `apply` itself does. There is no way
            // to measure that split from script alone: a crossing that does
            // nothing has to exist for the crossing to be priced.
            #[cfg(test)]
            {
                globals.set("__benchId", Func::from(|_id: u32| {}))?;
                globals.set("__benchName", Func::from(|_id: u32, _name: String| {}))?;
                globals.set(
                    "__benchArgs",
                    Func::from(|_id: u32, _name: String, _args: Arguments| {}),
                )?;
            }

            // Before the prelude, which builds the `window` object over these.
            overlay::install(ctx, &ctx.globals())?;
            window::install(ctx)?;

            prelude::install(ctx)?;

            // Registered exports live apart from the built-in module object.
            // Names such as `InputState` exist in both `gpui-base` and
            // `gpui-component`; sharing `__gpui` would make the latter silently
            // replace the former for every module that reads the global table.
            let module: Object = ctx.globals().get("__gpui")?;
            let component_module = Object::new(ctx.clone())?;
            ctx.globals()
                .set("__gpui_components", component_module.clone())?;
            for descriptor in self.components.states() {
                for method in descriptor.methods() {
                    let method_runtime = runtime.clone();
                    let kind = descriptor.kind();
                    let method = method.clone();
                    component_module.set(
                        format!("{}.{}", descriptor.export(), method.name()),
                        Func::from(
                            move |ctx: Ctx<'_>,
                                  proof: String,
                                  handle: u64,
                                  arguments: PlainDataArguments|
                                  -> JsResult<DataResult> {
                                let runtime = upgrade(&method_runtime, &ctx)?;
                                if proof != runtime.component_state_proof {
                                    return Err(Exception::throw_type(
                                        &ctx,
                                        "state belongs to another runtime",
                                    ));
                                }
                                if !method.is_readonly()
                                    && matches!(
                                        scope::current_phase(),
                                        Some(ScopePhase::Render | ScopePhase::Layout)
                                    )
                                {
                                    return Err(Exception::throw_type(
                                        &ctx,
                                        "state cannot be changed during render or layout",
                                    ));
                                }
                                runtime.flush_component_state_releases();
                                let call = {
                                    let store =
                                        runtime.component_states.try_borrow().map_err(|_| {
                                            Exception::throw_type(
                                                &ctx,
                                                "state registry is already borrowed",
                                            )
                                        })?;
                                    method
                                        .prepare(&store, handle, kind, arguments.0)
                                        .map_err(|e| state_operation_error(&ctx, e))?
                                };
                                scope::with_current(move |window, cx| call(window, cx))
                                    .ok_or_else(|| {
                                        Exception::throw_type(
                                            &ctx,
                                            "state operation requires a live host call",
                                        )
                                    })?
                                    .map(DataResult)
                                    .map_err(|e| state_operation_error(&ctx, e))
                            },
                        ),
                    )?;
                }
                let state_runtime = runtime.clone();
                let descriptor = descriptor.clone();
                component_module.set(
                    descriptor.export(),
                    Func::from(move |ctx: Ctx<'_>, arguments: Arguments| -> JsResult<u64> {
                        let runtime = upgrade(&state_runtime, &ctx)?;
                        runtime.retained_state_transaction(&ctx, &descriptor, &arguments)
                    }),
                )?;
            }
            for (id, descriptor) in self.components.registered() {
                for constructor_descriptor in descriptor.constructors() {
                    let constructor_runtime = runtime.clone();
                    let component_name = descriptor.name();
                    let constructor = constructor_descriptor.clone();
                    component_module.set(
                        constructor_descriptor.export(),
                        Func::from(
                            move |ctx: Ctx<'_>, arguments: Arguments| -> JsResult<SpecId> {
                                let runtime = upgrade(&constructor_runtime, &ctx)?;
                                if let Some(deprecation) = &constructor.deprecation() {
                                    runtime.warn_deprecated_export(
                                        constructor.export(),
                                        deprecation.replacement(),
                                        deprecation.message(),
                                    );
                                }
                                let payload = runtime.component_payload_transaction(
                                    &ctx,
                                    constructor.export(),
                                    constructor.arguments(),
                                    &arguments,
                                    |arguments| constructor.payload(arguments),
                                )?;
                                let component = crate::view::spec::RegisteredComponentSpec::new(
                                    id,
                                    component_name,
                                    payload,
                                );
                                Ok(runtime.push_node(Component::Registered(component)))
                            },
                        ),
                    )?;
                }
            }
            host::install(ctx, &module)?;
            host_modules::install(ctx)?;
            theme::install(ctx, &module)?;
            entities::install(ctx, &module, runtime.clone())?;
            dock::install(ctx, &module, runtime.clone())?;
            tasks::install(ctx, &module)?;
            // Standard Runtime constructors and prototypes must exist before
            // the sandbox freezes built-ins, or they would remain mutable.
            standard::install(ctx)?;
            sandbox::install(ctx)?;

            Ok(())
        })
    }
}
