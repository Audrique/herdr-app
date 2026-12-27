//! Keep native I/O behind the calling policy. Only capability-free
//! implementations come directly from the QuickJS standard library.
use rquickjs::{
    Ctx, Object, Result, Value,
    loader::{BuiltinResolver, ModuleLoader},
    module::{Declarations, Exports, ModuleDef},
};

mod connect;
mod console;
mod fetch;
mod fs;
mod net;
mod os;
mod process;
mod websocket;

#[cfg(test)]
pub(in crate::quickjs) fn direct_test_http_client()
-> std::result::Result<reqwest::blocking::Client, reqwest::Error> {
    fetch::direct_test_client()
}

/// Default and named imports share the same methods.
trait Namespace {
    const NAMED: &'static [&'static str];
    fn object<'js>(ctx: &Ctx<'js>) -> Result<Object<'js>>;
}

struct DefaultModule<T>(T);

impl<T: Namespace> ModuleDef for DefaultModule<T> {
    fn declare(declarations: &Declarations) -> Result<()> {
        declarations.declare("default")?;
        for name in T::NAMED {
            declarations.declare(*name)?;
        }
        Ok(())
    }

    fn evaluate<'js>(ctx: &Ctx<'js>, exports: &Exports<'js>) -> Result<()> {
        let object = T::object(ctx)?;
        for name in T::NAMED {
            exports.export(*name, object.get::<_, Value>(*name)?)?;
        }
        exports.export("default", object.into_value())?;
        Ok(())
    }
}

macro_rules! modules {
    ($($name:literal => $module:expr),+ $(,)?) => {
        #[cfg(test)]
        pub(super) const NAMES: &[&str] = &[$($name),+];

        pub(in crate::quickjs) fn resolver() -> BuiltinResolver {
            BuiltinResolver::default()$(.with_module($name))+
        }

        pub(in crate::quickjs) fn loader() -> ModuleLoader {
            ModuleLoader::default()$(.with_module($name, $module))+
        }
    };
}

modules! {
    "buffer" => quickjs_jit_stdlib::buffer::BufferModule,
    "console" => DefaultModule(console::Console),
    "crypto" => quickjs_jit_stdlib::crypto::CryptoModule,
    "fs/promises" => DefaultModule(fs::Files),
    "net" => DefaultModule(net::Net),
    "os" => DefaultModule(os::Os),
    "path" => quickjs_jit_stdlib::path::PathModule,
    "process" => DefaultModule(process::Process),
    "url" => quickjs_jit_stdlib::url::UrlModule,
    "websocket" => websocket::WebSocketModule,
    "zlib" => quickjs_jit_stdlib::zlib::ZlibModule,
}

pub(in crate::quickjs) fn install(ctx: &Ctx<'_>) -> Result<()> {
    // Order is significant: URL and Crypto consume Buffer-compatible byte
    // classes installed by the first initializer.
    quickjs_jit_stdlib::init(ctx)?;
    console::install(ctx)?;
    process::install(ctx)?;
    fetch::install(ctx)?;
    Ok(())
}
