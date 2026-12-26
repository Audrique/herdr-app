use crate::quickjs::ShellRuntime;
use crate::quickjs::components::data::{
    ComponentDataBudget, component_data_from_js, component_data_into_js,
};
use crate::quickjs::elements::element_id;
use crate::quickjs::elements::recording::TemporarySpecArena;
use crate::quickjs::execution::context::{ContextBinding, context_object};
use crate::quickjs::execution::events::RenderCall;
use crate::quickjs::execution::tasks;
use crate::runtime::scope;
use crate::runtime::scope::ScopePhase;
use crate::view::snapshot::RenderSnapshot;
use crate::view::spec::CallbackId;
use crate::{ComponentCallbackArgument, ComponentCallbackValue, ComponentDataValue};
use anyhow::Result;
use gpui::{App, Window};
use rquickjs::function::Args as JsArgs;
use rquickjs::{Array, Ctx, Exception, Result as JsResult, Value};
use std::rc::Rc;

fn push_component_callback_arguments<'js>(
    ctx: &Ctx<'js>,
    arguments: &mut JsArgs<'js>,
    values: &[ComponentCallbackArgument],
) -> JsResult<()> {
    for value in values {
        arguments.push_arg(callback_argument_to_js(ctx, value)?)?;
    }
    Ok(())
}

enum EventArguments<'a> {
    Scalar(&'a [ComponentCallbackArgument]),
    Data(&'a [ComponentDataValue]),
}

impl EventArguments<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Scalar(values) => values.len(),
            Self::Data(values) => values.len(),
        }
    }
}

/// One callback argument as a JavaScript value.
fn callback_argument_to_js<'js>(
    ctx: &Ctx<'js>,
    argument: &ComponentCallbackArgument,
) -> JsResult<Value<'js>> {
    use rquickjs::IntoJs as _;

    match argument {
        ComponentCallbackArgument::String(value) => value.clone().into_js(ctx),
        ComponentCallbackArgument::Number(value) => (*value).into_js(ctx),
        ComponentCallbackArgument::Boolean(value) => (*value).into_js(ctx),
        ComponentCallbackArgument::Array(values) => {
            let array = Array::new(ctx.clone())?;
            for (index, value) in values.iter().enumerate() {
                array.set(index, callback_argument_to_js(ctx, value)?)?;
            }
            array.into_js(ctx)
        }
    }
}

impl ShellRuntime {
    pub(crate) fn dispatch_component_callback_value(
        self: &Rc<Self>,
        id: CallbackId,
        arguments: &[ComponentCallbackArgument],
        window: &mut Window,
        cx: &mut App,
    ) -> Result<ComponentCallbackValue> {
        self.dispatch_component_event(id, EventArguments::Scalar(arguments), window, cx)
    }

    pub(crate) fn dispatch_component_event_data(
        self: &Rc<Self>,
        id: CallbackId,
        arguments: &[ComponentDataValue],
        window: &mut Window,
        cx: &mut App,
    ) -> Result<ComponentCallbackValue> {
        self.dispatch_component_event(id, EventArguments::Data(arguments), window, cx)
    }

    fn dispatch_component_event(
        self: &Rc<Self>,
        id: CallbackId,
        arguments: EventArguments<'_>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<ComponentCallbackValue> {
        let RenderCall {
            entry,
            generation,
            _guard,
        } = self.enter_callback(id, ScopePhase::Event, window, cx)?;
        let result = self.with_js(|ctx| {
            let handler = entry.value.clone().restore(ctx)?;
            let mut js_arguments = JsArgs::new(ctx.clone(), arguments.len() + 1);
            match arguments {
                EventArguments::Scalar(values) => {
                    for value in values {
                        js_arguments.push_arg(callback_argument_to_js(ctx, value)?)?;
                    }
                }
                EventArguments::Data(values) => {
                    for value in values {
                        js_arguments.push_arg(component_data_into_js(ctx, value)?)?;
                    }
                }
            }
            js_arguments.push_arg(context_object(ctx, ContextBinding::Call(generation))?)?;
            let value: Value<'_> = handler.call_arg(js_arguments)?;
            if value.is_null() || value.is_undefined() {
                Ok(ComponentCallbackValue::Null)
            } else if let Some(value) = value.as_bool() {
                Ok(ComponentCallbackValue::Boolean(value))
            } else if let Some(value) = value.as_number().filter(|value| value.is_finite()) {
                Ok(ComponentCallbackValue::Number(value))
            } else if let Some(value) = value.as_string() {
                Ok(ComponentCallbackValue::String(value.to_string()?))
            } else {
                Err(Exception::throw_type(
                    ctx,
                    "component callbacks may only return null, boolean, finite number, or string",
                ))
            }
        });
        tasks::drain_runtime_jobs(self, window, cx);
        result
    }

    pub(crate) fn dispatch_component_data_callback(
        self: &Rc<Self>,
        id: CallbackId,
        arguments: &[ComponentCallbackArgument],
        window: &mut Window,
        cx: &mut App,
    ) -> Result<ComponentDataValue> {
        self.metrics.time_frame_script(|| {
            let RenderCall {
                entry,
                generation,
                _guard,
            } = self.enter_callback(id, ScopePhase::Layout, window, cx)?;
            let temporary = TemporarySpecArena::enter(self);

            let result = self.with_js(|ctx| {
                let handler = entry.value.clone().restore(ctx)?;
                let mut args = JsArgs::new(ctx.clone(), arguments.len() + 1);
                push_component_callback_arguments(ctx, &mut args, arguments)?;
                args.push_arg(context_object(ctx, ContextBinding::Call(generation))?)?;
                let value: Value = handler.call_arg(args)?;
                component_data_from_js(ctx, value, 0, &mut ComponentDataBudget::default())
            });
            drop(temporary.finish());
            result
        })
    }

    pub(crate) fn dispatch_component_element_callback(
        self: &Rc<Self>,
        id: CallbackId,
        arguments: &[ComponentCallbackArgument],
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Option<gpui::AnyElement>> {
        self.metrics.time_frame_script(|| {
            let RenderCall {
                entry,
                generation,
                _guard,
            } = self.enter_callback(id, ScopePhase::Layout, window, cx)?;
            let temporary = TemporarySpecArena::enter(self);

            let described = self.with_js(|ctx| {
                let handler = entry.value.clone().restore(ctx)?;
                let mut args = JsArgs::new(ctx.clone(), arguments.len() + 1);
                push_component_callback_arguments(ctx, &mut args, arguments)?;
                args.push_arg(context_object(ctx, ContextBinding::Call(generation))?)?;
                let value: Value = handler.call_arg(args)?;
                if value.is_null() || value.is_undefined() {
                    Ok(None)
                } else {
                    element_id(ctx, &value).map(Some)
                }
            });
            let arena = temporary.finish();
            match described {
                Ok(Some(root)) => {
                    crate::materialize::try_materialize_subtree(self, &arena, root, window, cx)
                        .map(Some)
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            }
        })
    }

    pub(crate) fn dispatch_component_element_data_callback(
        self: &Rc<Self>,
        id: CallbackId,
        arguments: &[ComponentDataValue],
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Option<gpui::AnyElement>> {
        self.dispatch_inline_element_data(id, arguments, false, window, cx)
    }

    pub(crate) fn dispatch_inline_element_data(
        self: &Rc<Self>,
        id: CallbackId,
        arguments: &[ComponentDataValue],
        interactive: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Option<gpui::AnyElement>> {
        self.metrics.time_frame_script(|| {
            let RenderCall {
                entry,
                generation,
                _guard,
            } = self.enter_callback(id, ScopePhase::Layout, window, cx)?;
            let temporary = TemporarySpecArena::enter(self);

            let callback_generation = if interactive {
                anyhow::ensure!(
                    !self.callbacks.borrow().is_building(),
                    "inline renderer cannot nest callback recording"
                );
                Some(self.callbacks.borrow_mut().begin())
            } else {
                None
            };
            struct CallbackGuard<'a> {
                runtime: &'a ShellRuntime,
                previous: bool,
                active: bool,
            }
            impl Drop for CallbackGuard<'_> {
                fn drop(&mut self) {
                    self.runtime.interactive_inline_layout.set(self.previous);
                    if self.active {
                        self.runtime.callbacks.borrow_mut().abort();
                    }
                }
            }
            let mut callbacks = CallbackGuard {
                runtime: self,
                previous: self.interactive_inline_layout.replace(interactive),
                active: interactive,
            };
            let described = self.with_js(|ctx| {
                let handler = entry.value.clone().restore(ctx)?;
                let mut args = JsArgs::new(ctx.clone(), arguments.len() + 1);
                for argument in arguments {
                    args.push_arg(component_data_into_js(ctx, argument)?)?;
                }
                args.push_arg(context_object(ctx, ContextBinding::Call(generation))?)?;
                let value: Value = handler.call_arg(args)?;
                if value.is_null() || value.is_undefined() {
                    Ok(None)
                } else {
                    element_id(ctx, &value).map(Some)
                }
            });
            let arena = temporary.finish();
            match described {
                Ok(Some(root)) => {
                    if let Some(generation) = callback_generation {
                        self.callbacks.borrow_mut().commit();
                        callbacks.active = false;
                        let snapshot = RenderSnapshot::new(
                            self,
                            generation,
                            root,
                            arena,
                            entry.application.clone(),
                            entry.view.clone(),
                        );
                        let element = crate::materialize::try_materialize_subtree(
                            self,
                            snapshot.arena(),
                            root,
                            window,
                            cx,
                        )?;
                        use gpui::{InteractiveElement as _, IntoElement as _, ParentElement as _};
                        // The frame's event table holds the lease until the next frame replaces it.
                        Ok(Some(
                            gpui::div()
                                .child(element)
                                .on_mouse_move(move |_, _, _| {
                                    let _ = &snapshot;
                                })
                                .into_any_element(),
                        ))
                    } else {
                        crate::materialize::try_materialize_subtree(self, &arena, root, window, cx)
                            .map(Some)
                    }
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            }
        })
    }

    pub(crate) fn with_component_callback_event<R>(
        self: &Rc<Self>,
        id: CallbackId,
        window: &mut Window,
        cx: &mut App,
        body: impl FnOnce(&mut Window, &mut App) -> Result<R>,
    ) -> Result<R> {
        if let Some(phase) = scope::current_phase() {
            anyhow::ensure!(
                phase.allows_notify(),
                "component window effects are not allowed during the `{}` phase",
                phase.as_str()
            );
        }
        let _call = self.enter_callback(id, ScopePhase::Event, window, cx)?;
        body(window, cx)
    }
}
