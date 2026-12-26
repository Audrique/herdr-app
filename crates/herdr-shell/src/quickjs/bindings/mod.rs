//! Bind host operations before evaluating the prelude. Mods load only after
//! the sandbox has frozen the resulting constructors and prototypes.

pub(super) mod dock;
pub(super) mod entities;
pub(crate) mod host;
mod overlay;
pub(super) mod process;
mod sandbox;
mod theme;
mod window;

use crate::quickjs::{
    ShellRuntime,
    components::exports,
    elements::{constructors, methods},
    execution::{context::async_context_object, tasks},
    modules::{host as host_modules, standard},
    prelude,
    views::handles,
};
use anyhow::Result;
use rquickjs::{Object, function::Func};
use std::rc::Rc;

impl ShellRuntime {
    pub(super) fn install_globals(self: &Rc<Self>) -> Result<()> {
        let runtime = Rc::downgrade(self);
        self.with_js(move |ctx| {
            let globals = ctx.globals();
            globals.set("__async_cx", Func::from(async_context_object))?;
            constructors::install(&globals, &runtime)?;
            methods::install(&globals, &runtime)?;
            handles::install(&globals, &runtime)?;
            overlay::install(ctx, &globals)?;
            window::install(ctx)?;
            prelude::install(ctx, &self.components)?;

            // A registered component may have the same name as a builtin.
            exports::install(ctx, &runtime, &self.components)?;
            let module: Object = globals.get("__gpui")?;
            host::install(ctx, &module)?;
            host_modules::install(ctx)?;
            theme::install(ctx, &module)?;
            entities::install(ctx, &module, runtime.clone())?;
            dock::install(ctx, &module, runtime)?;
            tasks::install(ctx, &module)?;
            standard::install(ctx)?;
            sandbox::install(ctx)
        })
    }
}
