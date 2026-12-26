//! One closure per JS context. The helpers and accepted values stay private
//! to the installed methods, even when a mod modifies its global object.

use rquickjs::{Ctx, Function, Object, Result};

use crate::components::registry::ELEMENT_METHOD_VALUES;

const INSTALL: &str = concat!(
    "(checkedMethods) => {\n",
    include_str!("elements/prototype.js"),
    include_str!("elements/lists.js"),
    include_str!("elements/validation.js"),
    include_str!("elements/motion.js"),
    include_str!("elements/layout.js"),
    include_str!("elements/drawing.js"),
    include_str!("handles.js"),
    include_str!("dock.js"),
    include_str!("views.js"),
    include_str!("window.js"),
    include_str!("context.js"),
    include_str!("exports.js"),
    "}",
);

pub(super) fn install(ctx: &Ctx<'_>) -> Result<()> {
    let methods = Object::new(ctx.clone())?;
    for &(name, values) in ELEMENT_METHOD_VALUES {
        methods.set(name, values.to_vec())?;
    }
    let install: Function = ctx.eval(INSTALL)?;
    install.call((methods,))
}

#[cfg(test)]
mod tests;
