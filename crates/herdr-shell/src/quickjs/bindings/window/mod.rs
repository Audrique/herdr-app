//! Reads are available while drawing. Commands require a live event or task.
mod options;
mod overlays;
#[cfg(test)]
mod tests;

use gpui::{Window, WindowAppearance};
use rquickjs::{Ctx, Exception, Object, Result as JsResult, function::Func};

use crate::quickjs::execution::values::ArrayArg;
use crate::runtime::scope::{self, ScopePhase};
use crate::view::action::ShellAction;

/// Installs the host halves of the `window` measurement and control members.
pub(super) fn install(globals: &Object<'_>) -> JsResult<()> {
    overlays::install(globals)?;

    globals.set(
        "__window_rem_size",
        Func::from(|ctx: Ctx<'_>| -> JsResult<f32> {
            read(&ctx, "window.rem_size()", |window| {
                f32::from(window.rem_size())
            })
        }),
    )?;
    globals.set(
        "__window_line_height",
        Func::from(|ctx: Ctx<'_>| -> JsResult<f32> {
            read(&ctx, "window.line_height()", |window| {
                f32::from(window.line_height())
            })
        }),
    )?;
    globals.set("__window_viewport_size", Func::from(viewport_size))?;
    globals.set("__window_bounds", Func::from(bounds))?;
    globals.set("__window_mouse_position", Func::from(mouse_position))?;
    globals.set(
        "__window_appearance",
        Func::from(|ctx: Ctx<'_>| -> JsResult<String> {
            read(&ctx, "window.appearance()", |window| {
                appearance_name(window.appearance()).to_owned()
            })
        }),
    )?;
    globals.set(
        "__window_is_active",
        Func::from(|ctx: Ctx<'_>| -> JsResult<bool> {
            read(&ctx, "window.is_window_active()", Window::is_window_active)
        }),
    )?;
    globals.set(
        "__window_is_fullscreen",
        Func::from(|ctx: Ctx<'_>| -> JsResult<bool> {
            read(&ctx, "window.is_fullscreen()", Window::is_fullscreen)
        }),
    )?;
    globals.set(
        "__window_is_maximized",
        Func::from(|ctx: Ctx<'_>| -> JsResult<bool> {
            read(&ctx, "window.is_maximized()", Window::is_maximized)
        }),
    )?;

    globals.set(
        "__window_set_rem_size",
        Func::from(|ctx: Ctx<'_>, size: f32| -> JsResult<()> {
            write(&ctx, "window.set_rem_size()", |window, _| {
                window.set_rem_size(gpui::px(size));
            })
        }),
    )?;
    globals.set(
        "__window_refresh",
        Func::from(|ctx: Ctx<'_>| -> JsResult<()> {
            write(&ctx, "window.refresh()", |window, _| window.refresh())
        }),
    )?;
    globals.set(
        "__window_focus_next",
        Func::from(|ctx: Ctx<'_>| -> JsResult<()> {
            write(&ctx, "window.focus_next()", |window, app| {
                window.focus_next(app)
            })
        }),
    )?;
    globals.set(
        "__window_focus_prev",
        Func::from(|ctx: Ctx<'_>| -> JsResult<()> {
            write(&ctx, "window.focus_prev()", |window, app| {
                window.focus_prev(app)
            })
        }),
    )?;
    globals.set(
        "__window_activate",
        Func::from(|ctx: Ctx<'_>| -> JsResult<()> {
            write(&ctx, "window.activate_window()", |window, _| {
                window.activate_window()
            })
        }),
    )?;
    globals.set(
        "__window_minimize",
        Func::from(|ctx: Ctx<'_>| -> JsResult<()> {
            write(&ctx, "window.minimize_window()", |window, _| {
                window.minimize_window()
            })
        }),
    )?;
    globals.set(
        "__window_zoom",
        Func::from(|ctx: Ctx<'_>| -> JsResult<()> {
            write(&ctx, "window.zoom_window()", |window, _| {
                window.zoom_window()
            })
        }),
    )?;
    globals.set(
        "__window_toggle_fullscreen",
        Func::from(|ctx: Ctx<'_>| -> JsResult<()> {
            write(&ctx, "window.toggle_fullscreen()", |window, _| {
                window.toggle_fullscreen()
            })
        }),
    )?;

    globals.set("__bind_keys", Func::from(bind_keys))?;
    globals.set(
        "__dispatch_action",
        Func::from(|ctx: Ctx<'_>, action: String| -> JsResult<()> {
            if action.is_empty() {
                return Err(Exception::throw_type(
                    &ctx,
                    "window.dispatch_action(action) expects a non-empty action name",
                ));
            }
            write(&ctx, "window.dispatch_action()", |window, app| {
                window.dispatch_action(Box::new(ShellAction::new(action)), app);
            })
        }),
    )?;

    Ok(())
}

fn bind_keys(ctx: Ctx<'_>, ArrayArg(bindings): ArrayArg<Object<'_>>) -> JsResult<u32> {
    const API: &str = "cx.bind_keys()";
    permit_change(&ctx, API)?;
    // Read getters outside the app borrow. Install only after every entry
    // has been parsed for this OS with Desktop's unmapped keyboard policy.
    let os = with_window(&ctx, API, |_, app| app.platform_info().os)?;
    let mut parsed = Vec::with_capacity(bindings.len());
    for (index, binding) in bindings.iter().enumerate() {
        let keystroke: String = binding.get("keystroke").map_err(|_| {
            Exception::throw_type(
                &ctx,
                &format!("binding {index} needs a `keystroke`, such as \"cmd-s\""),
            )
        })?;
        let action: String = binding.get("action").map_err(|_| {
            Exception::throw_type(
                &ctx,
                &format!("binding {index} needs an `action`, such as \"save\""),
            )
        })?;
        if action.is_empty() {
            return Err(Exception::throw_type(
                &ctx,
                &format!("binding {index} has an empty `action`"),
            ));
        }
        if keystroke.trim().is_empty() {
            return Err(Exception::throw_type(
                &ctx,
                &format!("binding {index} has an empty `keystroke`"),
            ));
        }
        let context = binding
            .get::<_, Option<String>>("context")?
            .map(|source| {
                gpui::KeyBindingContextPredicate::parse(&source)
                    .map(std::rc::Rc::new)
                    .map_err(|error| {
                        Exception::throw_type(
                            &ctx,
                            &format!(
                                "binding {index} has an unparsable `context` `{source}`: {error}"
                            ),
                        )
                    })
            })
            .transpose()?;
        let key = gpui::KeyBinding::load_with_dummy_mapper(
            &keystroke,
            Box::new(ShellAction::new(action)),
            context,
            false,
            None,
            os,
        )
        .map_err(|error| {
            Exception::throw_type(
                &ctx,
                &format!("binding {index} has an unparsable keystroke `{keystroke}`: {error}"),
            )
        })?;
        parsed.push(key);
    }
    let installed = parsed.len() as u32;
    with_window(&ctx, API, |_, app| app.bind_keys(parsed))?;
    Ok(installed)
}

fn viewport_size<'js>(ctx: Ctx<'js>) -> JsResult<Object<'js>> {
    let size = read(&ctx, "window.viewport_size()", |window| {
        window.viewport_size()
    })?;
    let object = Object::new(ctx)?;
    object.set("width", f32::from(size.width))?;
    object.set("height", f32::from(size.height))?;
    Ok(object)
}

fn bounds<'js>(ctx: Ctx<'js>) -> JsResult<Object<'js>> {
    let bounds = read(&ctx, "window.bounds()", |window| window.bounds())?;
    let object = Object::new(ctx)?;
    object.set("x", f32::from(bounds.origin.x))?;
    object.set("y", f32::from(bounds.origin.y))?;
    object.set("width", f32::from(bounds.size.width))?;
    object.set("height", f32::from(bounds.size.height))?;
    Ok(object)
}

fn mouse_position<'js>(ctx: Ctx<'js>) -> JsResult<Object<'js>> {
    let position = read(&ctx, "window.mouse_position()", |window| {
        window.mouse_position()
    })?;
    let object = Object::new(ctx)?;
    object.set("x", f32::from(position.x))?;
    object.set("y", f32::from(position.y))?;
    Ok(object)
}

/// The four platform appearances, as the two a script can act on.
///
/// The vibrancy variants differ in how the platform paints *behind* the
/// window, which a script cannot influence and does not need to branch on —
/// what it needs to know is whether it is drawing on light or on dark.
///
/// A free function so it can be tested against all four. The test window
/// reports `Light` and offers no way to change it from outside GPUI, so
/// exercising this through a rendered window would only ever prove one arm —
/// the same hole that let a platform-dependent keystroke spelling ship here.
fn appearance_name(appearance: WindowAppearance) -> &'static str {
    match appearance {
        WindowAppearance::Dark | WindowAppearance::VibrantDark => "dark",
        WindowAppearance::Light | WindowAppearance::VibrantLight => "light",
    }
}

fn read<R>(ctx: &Ctx<'_>, api: &str, body: impl FnOnce(&Window) -> R) -> JsResult<R> {
    with_window(ctx, api, |window, _| body(window))
}

fn with_window<R>(
    ctx: &Ctx<'_>,
    api: &str,
    body: impl FnOnce(&mut Window, &mut gpui::App) -> R,
) -> JsResult<R> {
    scope::with_current(body)
        .ok_or_else(|| Exception::throw_type(ctx, &format!("{api} needs a live host call")))
}

fn permit_change(ctx: &Ctx<'_>, api: &str) -> JsResult<()> {
    let phase = scope::current_phase();
    if phase.is_some_and(ScopePhase::allows_notify) {
        return Ok(());
    }
    Err(Exception::throw_type(
        ctx,
        &format!(
            "{api} is not allowed during the `{}` phase. Change the window from an event handler or a task.",
            phase.map(ScopePhase::as_str).unwrap_or("none")
        ),
    ))
}

fn write<R>(
    ctx: &Ctx<'_>,
    api: &str,
    body: impl FnOnce(&mut Window, &mut gpui::App) -> R,
) -> JsResult<R> {
    permit_change(ctx, api)?;
    with_window(ctx, api, body)
}
