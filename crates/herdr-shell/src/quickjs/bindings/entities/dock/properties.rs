use super::{LiveDock, finite_non_negative, placement_of};
use gpui::px;
use gpui_base::dock::{DockArea, DockPlacement};
use rquickjs::{Ctx, FromJs, Object, Result as JsResult, Value, function::Func};

struct Placement(DockPlacement);
impl<'js> FromJs<'js> for Placement {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        placement_of(ctx, &String::from_js(ctx, value)?).map(Self)
    }
}

pub(super) fn install(globals: &Object<'_>) -> JsResult<()> {
    globals.set(
        "__dock_is_open",
        Func::from(|ctx: Ctx<'_>, dock: LiveDock, placement: Placement| {
            dock.read(&ctx, "is_dock_open(placement)", |area, _| {
                area.is_dock_open(placement.0)
            })
        }),
    )?;
    globals.set(
        "__dock_has",
        Func::from(|ctx: Ctx<'_>, dock: LiveDock, placement: Placement| {
            dock.read(&ctx, "has_dock(placement)", |area, _| {
                area.has_dock(placement.0)
            })
        }),
    )?;
    globals.set(
        "__dock_size",
        Func::from(|ctx: Ctx<'_>, dock: LiveDock, placement: Placement| {
            dock.read(&ctx, "dock_size(placement)", |area, _| {
                area.dock_size(placement.0).map(f32::from)
            })
        }),
    )?;
    globals.set(
        "__dock_toggle",
        Func::from(|ctx: Ctx<'_>, dock: LiveDock, placement: Placement| {
            dock.update(&ctx, "toggle_dock(placement)", |area, window, cx| {
                area.toggle_dock(placement.0, window, cx)
            })
        }),
    )?;
    globals.set(
        "__dock_remove",
        Func::from(|ctx: Ctx<'_>, dock: LiveDock, placement: Placement| {
            dock.update(&ctx, "remove_dock(placement)", |area, window, cx| {
                area.remove_dock(placement.0, window, cx)
            })
        }),
    )?;
    globals.set(
        "__dock_set_size",
        Func::from(
            |ctx: Ctx<'_>, dock: LiveDock, placement: Placement, value: f32| {
                const API: &str = "set_dock_size(placement, size)";
                finite_non_negative(&ctx, value, API)?;
                dock.update(&ctx, API, |area, window, cx| {
                    area.set_dock_size(placement.0, px(value), window, cx)
                })
            },
        ),
    )?;
    globals.set(
        "__dock_set_collapsible",
        Func::from(
            |ctx: Ctx<'_>, dock: LiveDock, placement: Placement, value: bool| {
                dock.update(
                    &ctx,
                    "set_dock_collapsible(placement, collapsible)",
                    |area, window, cx| area.set_dock_collapsible(placement.0, value, window, cx),
                )
            },
        ),
    )?;
    globals.set(
        "__dock_is_locked",
        Func::from(|ctx: Ctx<'_>, dock: LiveDock| {
            dock.read(&ctx, "is_locked()", |area, _| area.is_locked())
        }),
    )?;
    globals.set(
        "__dock_set_locked",
        Func::from(|ctx: Ctx<'_>, dock: LiveDock, locked: bool| {
            dock.update(&ctx, "set_locked(locked)", |area, window, cx| {
                area.set_locked(locked, window, cx)
            })
        }),
    )?;
    globals.set(
        "__dock_is_zoomed",
        Func::from(|ctx: Ctx<'_>, dock: LiveDock| {
            dock.read(&ctx, "is_zoomed()", |area, _| area.is_zoomed())
        }),
    )?;
    globals.set(
        "__dock_zoom_out",
        Func::from(|ctx: Ctx<'_>, dock: LiveDock| {
            dock.update(&ctx, "zoom_out()", DockArea::set_zoomed_out)
        }),
    )
}
