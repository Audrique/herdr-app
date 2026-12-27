use super::{arguments::Arguments, properties};
use crate::components::{mouse, style};
use crate::quickjs::ShellRuntime;
use crate::runtime::value::Bridged;
use crate::view::spec::{DockAction, SpecId, SpecOp, methods::BuilderMethod, motion::Animation};
use rquickjs::{Ctx, Exception, Result as JsResult};

pub(in crate::quickjs) fn unknown_method(name: &str) -> String {
    match style::suggest(name) {
        Some(candidate) => format!("unknown element method `{name}` (did you mean `{candidate}`?)"),
        None => format!(
            "unknown element method `{name}`; it is neither a style method nor one of \
             child, children, when, on_click, on_change, disabled, selected, checked, \
             overflow_scroll, overflow_x_scroll, overflow_y_scroll, overflow_scrollbar, \
             overflow_x_scrollbar, overflow_y_scrollbar"
        ),
    }
}

impl ShellRuntime {
    pub(in crate::quickjs) fn apply(
        &self,
        ctx: &Ctx<'_>,
        id: SpecId,
        method: &str,
        args: Arguments,
    ) -> JsResult<()> {
        let op = match method {
            "child" => return self.attach(ctx, id, args.element(ctx)?),
            "on_action" => {
                let action = match args.first_value() {
                    Some(Bridged::Str(name)) if !name.is_empty() => name.as_str().into(),
                    _ => {
                        return Err(Exception::throw_type(
                            ctx,
                            "on_action(action, handler) expects the action's name first, as a non-empty string",
                        ));
                    }
                };
                let handler = args.handler_at(1).ok_or_else(|| {
                    Exception::throw_type(
                        ctx,
                        "on_action(action, handler) expects a function second",
                    )
                })?;
                SpecOp::ActionCallback(action, self.record_handler(ctx, method, handler)?)
            }
            _ => match BuilderMethod::parse(method) {
                Some(BuilderMethod::Slot(slot)) => SpecOp::Slot(slot, args.element(ctx)?),
                Some(BuilderMethod::MouseEvent(event)) => {
                    let button = match args.first_value() {
                        Some(Bridged::Str(key)) => mouse::parse(key).ok_or_else(|| {
                            Exception::throw_type(
                                ctx,
                                &format!(
                                    "`{key}` is not a mouse button; expected {}",
                                    mouse::names().join(", ")
                                ),
                            )
                        })?,
                        _ => {
                            return Err(Exception::throw_type(
                                ctx,
                                &format!(
                                    "{method}(button, handler) expects a button first: {}",
                                    mouse::names().join(", ")
                                ),
                            ));
                        }
                    };
                    let handler = args.handler_at(1).ok_or_else(|| {
                        Exception::throw_type(
                            ctx,
                            &format!("{method}(button, handler) expects a function second"),
                        )
                    })?;
                    SpecOp::Mouse(event, button, self.record_handler(ctx, method, handler)?)
                }
                Some(BuilderMethod::Event(event)) => {
                    SpecOp::Callback(event, self.handler(ctx, method, args)?)
                }
                Some(BuilderMethod::ChromeHook(hook)) => {
                    SpecOp::Chrome(hook, self.handler(ctx, method, args)?)
                }
                Some(BuilderMethod::Property(property)) => {
                    let params = args.values(method)?;
                    properties::validate(ctx, property, &params)?;
                    SpecOp::Property(property, params)
                }
                Some(BuilderMethod::MotionMethod(motion)) => {
                    let animation =
                        Animation::parse(motion, args.values(method)?).map_err(|error| {
                            Exception::throw_type(ctx, &format!("{method}: {error}"))
                        })?;
                    SpecOp::Motion(animation)
                }
                Some(BuilderMethod::PathMethod(command)) => {
                    SpecOp::Path(command, args.values(method)?)
                }
                Some(BuilderMethod::DockMethod(command)) => {
                    let action =
                        DockAction::parse(command, &args.values(method)?).map_err(|error| {
                            Exception::throw_type(ctx, &format!("{method}: {error}"))
                        })?;
                    SpecOp::Dock(action)
                }
                Some(BuilderMethod::StateStyle(_)) | None => {
                    if let Some(index) = style::nullary_index(method) {
                        SpecOp::NullaryStyle(index)
                    } else if let Some(parameter) = style::parameter(method) {
                        return self.record_param_style(ctx, id, parameter, args.first());
                    } else {
                        return Err(Exception::throw_type(ctx, &unknown_method(method)));
                    }
                }
            },
        };
        self.record_op(ctx, id, op)
    }

    fn handler(
        &self,
        ctx: &Ctx<'_>,
        method: &str,
        args: Arguments,
    ) -> JsResult<crate::view::spec::CallbackId> {
        let handler = args.handler_at(0).ok_or_else(|| {
            Exception::throw_type(ctx, &format!("{method}(handler) expects a function"))
        })?;
        self.record_handler(ctx, method, handler)
    }
}
