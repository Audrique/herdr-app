//! One closure per JS context. The helpers and accepted values stay private
//! to the installed methods, even when a mod modifies its global object.

use rquickjs::{Ctx, Function, Object, Result};

use crate::{
    components::{mouse, style},
    runtime::placement,
    view::spec::methods::{BuilderMethod, Property},
};

fn checked_methods() -> [(&'static str, Vec<&'static str>); 4] {
    [
        ("anchor", placement::ANCHOR_NAMES.to_vec()),
        ("axis", vec!["horizontal", "vertical"]),
        ("mode", vec!["scrolling", "hover", "always"]),
        ("mouse_button", mouse::names()),
    ]
}

const INSTALL: &str = concat!(
    "(checkedMethods, nullary, indexes, parametric, bindings, dockPlacements) => {\n",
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

fn method_names<'js>(ctx: &Ctx<'js>) -> Result<Object<'js>> {
    let mut simple = vec!["on_action"];
    let mut slots = Vec::new();
    let mut states = Vec::new();
    let mut chrome = Vec::new();
    for &(name, method) in BuilderMethod::ALL {
        match method {
            BuilderMethod::Slot(_) => slots.push(name),
            BuilderMethod::StateStyle(_) => states.push(name),
            BuilderMethod::ChromeHook(_) => chrome.push(name),
            // These have their own wrappers for handles, validation or component-specific methods.
            BuilderMethod::MotionMethod(_)
            | BuilderMethod::PathMethod(_)
            | BuilderMethod::DockMethod(_)
            | BuilderMethod::Property(
                Property::TrackFocus
                | Property::TrackScroll
                | Property::ContentFocusHandle
                | Property::DragPaths
                | Property::Mode
                | Property::ScrollSize
                | Property::PanelVisible
                | Property::PanelSize
                | Property::SizeRange
                | Property::Axis
                | Property::Anchor
                | Property::FrameBudget
                | Property::MouseButton
                | Property::OpenDelay
                | Property::CloseDelay,
            ) => {}
            BuilderMethod::Event(_) | BuilderMethod::MouseEvent(_) | BuilderMethod::Property(_) => {
                simple.push(name)
            }
        }
    }
    let bindings = Object::new(ctx.clone())?;
    bindings.set("simple", simple)?;
    bindings.set("slots", slots)?;
    bindings.set("states", states)?;
    bindings.set("chrome", chrome)?;
    Ok(bindings)
}

pub(super) fn install(ctx: &Ctx<'_>) -> Result<()> {
    let methods = Object::new(ctx.clone())?;
    for (name, values) in checked_methods() {
        methods.set(name, values)?;
    }

    let (nullary, indexes): (Vec<_>, Vec<_>) = style::nullary_styles().into_iter().unzip();
    let parametric = style::param_styles().collect::<Vec<_>>();
    let install: Function = ctx.eval(INSTALL)?;
    install.call((
        methods,
        nullary,
        indexes,
        parametric,
        method_names(ctx)?,
        placement::DOCK_PLACEMENTS.to_vec(),
    ))
}

#[cfg(test)]
mod tests;
