use crate::quickjs::execution::values::to_json;
use rquickjs::{
    Ctx, FromJs, Object, Result as JsResult, Value,
    function::{Func, Rest},
};

pub(super) struct Console;
impl super::Namespace for Console {
    const NAMED: &[&str] = &[];
    fn object<'js>(ctx: &Ctx<'js>) -> JsResult<Object<'js>> {
        ctx.globals().get("console")
    }
}

const SCRIPT_TARGET: &str = "gpui_shell::script";

pub(super) fn install(ctx: &Ctx<'_>) -> JsResult<()> {
    let log = Object::new(ctx.clone())?;
    macro_rules! method {
        ($name:literal, $level:ident) => {
            log.set($name, Func::from(|message: Printable, args: Rest<Printable>| {
                tracing::$level!(target: SCRIPT_TARGET, "{}", line(message, args));
            }))?;
        };
    }
    method!("debug", debug);
    method!("info", info);
    method!("log", info);
    method!("warn", warn);
    method!("error", error);
    ctx.globals().set("console", log)
}

fn line(message: Printable, rest: Rest<Printable>) -> String {
    let mut line = message.0;
    for argument in rest.0 {
        line.push(' ');
        line.push_str(&argument.0);
    }
    line
}

struct Printable(String);

impl<'js> FromJs<'js> for Printable {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        if let Some(text) = value.as_string() {
            return Ok(Self(text.to_string()?));
        }
        if value.is_undefined() {
            return Ok(Self("undefined".into()));
        }
        if value.is_function() {
            return Ok(Self("[function]".into()));
        }
        // Structured values print as JSON, which is what an author reading a
        // log wants to see; anything the conversion refuses prints as a
        // placeholder rather than aborting the call it was describing.
        Ok(match to_json(ctx, &value) {
            Ok(json) => Self(json.to_string()),
            Err(_) => {
                ctx.catch();
                Self("[unprintable]".into())
            }
        })
    }
}

#[test]
fn logging_plain_values_and_extreme_sparse_arrays_needs_no_grant() {
    let runtime = crate::ShellRuntime::new_isolated().unwrap();
    runtime
        .with_js(|ctx| {
            ctx.eval::<(), _>(
                r#"
                console.info("loaded", 3, { ok: true });
                const sparse = [];
                sparse.length = 0xffffffff;
                console.info(sparse);
            "#,
            )
        })
        .unwrap();
}
