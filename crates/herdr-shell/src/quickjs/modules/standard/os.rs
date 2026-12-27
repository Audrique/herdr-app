use rquickjs::{Ctx, Object, Result, function::Func};

pub(super) struct Os;

impl super::Namespace for Os {
    const NAMED: &[&str] = &["platform", "arch", "EOL"];
    fn object<'js>(ctx: &Ctx<'js>) -> Result<Object<'js>> {
        let os = Object::new(ctx.clone())?;
        os.set("platform", Func::from(|| std::env::consts::OS))?;
        os.set("arch", Func::from(|| std::env::consts::ARCH))?;
        os.set("EOL", if cfg!(windows) { "\r\n" } else { "\n" })?;
        Ok(os)
    }
}
