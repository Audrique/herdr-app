use anyhow::anyhow;
use rquickjs::{Ctx, Error as JsError, Value};

/// Turns a QuickJS error into a message that includes the script's own stack,
/// which is the part an author actually needs.
#[derive(Debug)]
pub(in crate::quickjs) struct CodeError {
    pub(in crate::quickjs) message: String,
    pub(in crate::quickjs) cacheable: bool,
}

impl std::fmt::Display for CodeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CodeError {}

impl CodeError {
    pub(in crate::quickjs) fn capture(ctx: &Ctx<'_>, error: JsError) -> Self {
        if !matches!(error, JsError::Exception) {
            return Self {
                cacheable: matches!(
                    error,
                    JsError::Resolving { .. } | JsError::DuplicateExports | JsError::InvalidExport
                ),
                message: error.to_string(),
            };
        }
        let value = ctx.catch();
        // The engine marks interrupts uncatchable. Its OOM exception has no
        // distinct class; inspect that native InternalError before formatting.
        let interrupted = unsafe { rquickjs::qjs::JS_IsUncatchableError(value.as_raw()) };
        let out_of_memory = value.as_exception().is_some_and(|error| {
            error.message().as_deref() == Some("out of memory")
                && error
                    .as_object()
                    .get::<_, String>("name")
                    .is_ok_and(|name| name == "InternalError")
        });
        let cacheable = !value.is_null() && !interrupted && !out_of_memory;
        Self {
            message: describe_exception(&value),
            cacheable,
        }
    }
}

pub(in crate::quickjs) fn describe(ctx: &Ctx<'_>, error: JsError) -> String {
    if !matches!(error, JsError::Exception) {
        return error.to_string();
    }
    describe_exception(&ctx.catch())
}

fn describe_exception(value: &Value<'_>) -> String {
    match value.as_exception() {
        Some(exception) => match exception.stack() {
            Some(stack) => format!(
                "{}\n{stack}",
                exception.message().unwrap_or_else(|| "error".into())
            ),
            None => exception.message().unwrap_or_else(|| "error".into()),
        },
        None => format!("{value:?}"),
    }
}

pub(in crate::quickjs) fn js_setup_error(error: JsError) -> anyhow::Error {
    anyhow!("failed to start the JavaScript runtime: {error}")
}

pub(super) fn describe_rejection<'js>(ctx: &Ctx<'js>, value: &Value<'js>) -> String {
    if value.as_exception().is_some() {
        return describe_exception(value);
    }
    if let Some(text) = value.as_string().and_then(|text| text.to_string().ok()) {
        return text;
    }

    match ctx.json_stringify(value.clone()) {
        Ok(Some(text)) => text.to_string().unwrap_or_else(|_| format!("{value:?}")),
        _ => format!("{value:?}"),
    }
}
