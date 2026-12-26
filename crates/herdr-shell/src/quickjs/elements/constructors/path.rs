use crate::quickjs::{ShellRuntime, upgrade};
use crate::view::spec::{Component, SpecId};
use rquickjs::function::Func;
use rquickjs::{Array, Ctx, Exception, Object, Result as JsResult};
use std::rc::Weak;

pub(super) fn install(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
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
                let value_count = crate::quickjs::modules::host::bridge_array_len(&ctx, &values)?;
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
                    "linear-gradient" => crate::view::spec::BackgroundKind::LinearGradient {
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
                    },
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

    Ok(())
}
