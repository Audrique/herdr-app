use super::{
    options::{OPEN_DIALOG, PUSH_TOAST, SHOW_FPS_MONITOR, parse_placement},
    with_window, write,
};
use crate::{
    quickjs::ViewObject,
    runtime::scope,
    view::{
        ScriptView,
        root::{DialogOptions, FpsHudRequest, ShellRoot, ToastRequest},
    },
};
use gpui::{AnyView, App, AppContext as _, Context, Window};
use gpui_base::Placement;
use rquickjs::{
    Ctx, Exception, FromJs, Object, Persistent, Result as JsResult, Value,
    function::{Func, Opt},
};

const CLOSE_DIALOG: &str = "window.close_dialog()";
const CLOSE_ALL_DIALOGS: &str = "window.close_all_dialogs()";
const OPEN_SHEET: &str = "window.open_sheet(content)";
const OPEN_SHEET_AT: &str = "window.open_sheet_at(placement, content)";
const CLOSE_SHEET: &str = "window.close_sheet()";
const REMOVE_TOAST: &str = "window.remove_toast(id)";
const CLEAR_TOASTS: &str = "window.clear_toasts()";
const HIDE_FPS_MONITOR: &str = "hide_fps_monitor()";
const FPS_MONITOR_VISIBLE: &str = "fps_monitor_visible()";

pub(super) fn install(globals: &Object<'_>) -> JsResult<()> {
    globals.set(
        "__open_dialog",
        Func::from(
            |ctx: Ctx<'_>, content: ViewInstance, options: Opt<DialogOptions>| {
                change(&ctx, OPEN_DIALOG, |root, window, cx| {
                    root.open_dialog_with(
                        content.mount(&ctx, cx)?,
                        options.0.unwrap_or_default(),
                        window,
                        cx,
                    );
                    Ok(root.dialog_count() as u32)
                })
            },
        ),
    )?;
    globals.set(
        "__close_dialog",
        Func::from(|ctx: Ctx<'_>| {
            change(&ctx, CLOSE_DIALOG, |root, window, cx| {
                Ok(root.close_dialog(window, cx))
            })
        }),
    )?;
    globals.set(
        "__close_all_dialogs",
        Func::from(|ctx: Ctx<'_>| {
            change(&ctx, CLOSE_ALL_DIALOGS, |root, window, cx| {
                Ok(root.close_all_dialogs(window, cx) as u32)
            })
        }),
    )?;
    globals.set(
        "__has_active_dialog",
        Func::from(|ctx: Ctx<'_>| {
            inspect(&ctx, "window.has_active_dialog()", |root| {
                root.dialog_count() > 0
            })
        }),
    )?;
    globals.set(
        "__open_sheet",
        Func::from(
            |ctx: Ctx<'_>, placement: Option<String>, content: ViewInstance| {
                let api = if placement.is_some() {
                    OPEN_SHEET_AT
                } else {
                    OPEN_SHEET
                };
                change(&ctx, api, |root, window, cx| {
                    let side = placement
                        .as_deref()
                        .map(|name| parse_placement(&ctx, name))
                        .transpose()?
                        .unwrap_or(Placement::Right);
                    root.open_sheet(side, content.mount(&ctx, cx)?, window, cx);
                    Ok(())
                })
            },
        ),
    )?;
    globals.set(
        "__close_sheet",
        Func::from(|ctx: Ctx<'_>| {
            change(&ctx, CLOSE_SHEET, |root, window, cx| {
                Ok(root.close_sheet(window, cx))
            })
        }),
    )?;
    globals.set(
        "__has_active_sheet",
        Func::from(|ctx: Ctx<'_>| {
            inspect(&ctx, "window.has_active_sheet()", |root| {
                root.sheet().is_some()
            })
        }),
    )?;
    globals.set(
        "__push_toast",
        Func::from(|ctx: Ctx<'_>, toast: ToastRequest| {
            change(&ctx, PUSH_TOAST, |root, window, cx| {
                Ok(root.push_toast(toast, window, cx).to_string())
            })
        }),
    )?;
    globals.set(
        "__remove_toast",
        Func::from(|ctx: Ctx<'_>, id: String| {
            change(&ctx, REMOVE_TOAST, |root, _, cx| {
                Ok(root.remove_toast(id, cx))
            })
        }),
    )?;
    globals.set(
        "__clear_toasts",
        Func::from(|ctx: Ctx<'_>| {
            change(&ctx, CLEAR_TOASTS, |root, _, cx| {
                Ok(root.clear_toasts(cx) as u32)
            })
        }),
    )?;
    globals.set(
        "__show_fps_monitor",
        Func::from(|ctx: Ctx<'_>, options: Opt<FpsHudRequest>| {
            change(&ctx, SHOW_FPS_MONITOR, |root, _, cx| {
                root.show_fps_monitor(options.0.unwrap_or_default(), cx);
                Ok(())
            })
        }),
    )?;
    globals.set(
        "__hide_fps_monitor",
        Func::from(|ctx: Ctx<'_>| {
            change(&ctx, HIDE_FPS_MONITOR, |root, _, cx| {
                Ok(root.hide_fps_monitor(cx))
            })
        }),
    )?;
    globals.set(
        "__fps_monitor_visible",
        Func::from(|ctx: Ctx<'_>| {
            inspect(&ctx, FPS_MONITOR_VISIBLE, ShellRoot::fps_monitor_visible)
        }),
    )
}

fn missing_root(ctx: &Ctx<'_>, api: &str) -> rquickjs::Error {
    Exception::throw_type(
        ctx,
        &format!("{api} needs a ShellRoot as the window's first view"),
    )
}

fn inspect<R>(ctx: &Ctx<'_>, api: &str, query: impl FnOnce(&ShellRoot) -> R) -> JsResult<R> {
    with_window(ctx, api, |window, app| {
        let root = window.root::<ShellRoot>().flatten()?;
        Some(query(root.read(app)))
    })?
    .ok_or_else(|| missing_root(ctx, api))
}

fn change<R>(
    ctx: &Ctx<'_>,
    api: &str,
    body: impl FnOnce(&mut ShellRoot, &mut Window, &mut Context<ShellRoot>) -> JsResult<R>,
) -> JsResult<R> {
    write(ctx, api, |window, app| ShellRoot::update(window, app, body))?
        .ok_or_else(|| missing_root(ctx, api))?
}

// The prelude wraps the content function as an object with a render method.
struct ViewInstance(ViewObject);
impl ViewInstance {
    fn mount(self, ctx: &Ctx<'_>, cx: &mut App) -> JsResult<AnyView> {
        let runtime = scope::current_runtime()
            .ok_or_else(|| Exception::throw_type(ctx, "an overlay needs a live script call"))?;
        let policy = scope::policy();
        Ok(cx
            .new(|cx| ScriptView::nested(runtime, self.0, policy, cx.entity_id()))
            .into())
    }
}

impl<'js> FromJs<'js> for ViewInstance {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let Some(object) = value.into_object() else {
            return Err(Exception::throw_type(
                ctx,
                "expected a function returning an element; open_dialog and open_sheet take \
                 a function, not an element and not a view class",
            ));
        };
        Ok(Self(ViewObject::new(
            Persistent::save(ctx, object),
            None,
            scope::current_application_generation(),
        )))
    }
}
