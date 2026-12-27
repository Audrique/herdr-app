//! Keep reads and simple properties synchronous. Operations that create
//! script views run in the same queue as cx.new after the VM unlocks.
mod chrome;
mod properties;

use gpui::{App, Context, Entity, Window};
use gpui_base::dock::{DockArea, DockPlacement, PanelId};
use rquickjs::{Ctx, Exception, FromJs, Object, Result as JsResult, Value, function::Func};
use std::rc::{Rc, Weak};

use super::{
    entity_limit_reached, needs_call, refuse_creation_in_render, refuse_mutation_in_render,
};
use crate::{
    quickjs::{
        ShellRuntime, ViewClass, ViewType, execution::values::to_json, upgrade,
        views::dock::DockEdit,
    },
    runtime::{entities::EntityHandle, placement::dock_placement, scope},
    view::{
        dock::{PanelSettings, ScriptDockSkin, list_panels, panel_name},
        spec::Component,
    },
};

struct LiveDock {
    runtime: Rc<ShellRuntime>,
    area: Entity<DockArea>,
    handle: EntityHandle,
}

// A dock handle is only usable in the calling runtime's current store.
impl<'js> FromJs<'js> for LiveDock {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let handle = EntityHandle::from_js(ctx, value)?;
        let runtime = scope::current_runtime().ok_or_else(|| needs_call(ctx, "DockArea"))?;
        let area = runtime
            .entities()
            .dock(handle)
            .ok_or_else(|| Exception::throw_type(ctx, "this dock area has been released"))?;
        Ok(Self {
            runtime,
            area,
            handle,
        })
    }
}

impl LiveDock {
    fn read<T>(
        &self,
        ctx: &Ctx<'_>,
        api: &str,
        f: impl FnOnce(&DockArea, &App) -> T,
    ) -> JsResult<T> {
        scope::with_current_app(|cx| f(self.area.read(cx), cx)).ok_or_else(|| needs_call(ctx, api))
    }

    fn update(
        &self,
        ctx: &Ctx<'_>,
        api: &str,
        f: impl FnOnce(&mut DockArea, &mut Window, &mut Context<DockArea>),
    ) -> JsResult<()> {
        refuse_mutation_in_render(ctx, api)?;
        scope::with_current(|window, cx| self.area.update(cx, |area, cx| f(area, window, cx)))
            .ok_or_else(|| needs_call(ctx, api))
    }

    fn queue(
        &self,
        ctx: &Ctx<'_>,
        api: &str,
        edit: impl FnOnce() -> JsResult<DockEdit>,
    ) -> JsResult<()> {
        refuse_mutation_in_render(ctx, api)?;
        self.runtime.queue_dock_edit(ctx, self.handle, edit()?, api)
    }
}

pub(super) fn install(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    let create = runtime.clone();
    globals.set(
        "__dock_area_new",
        Func::from(
            move |ctx: Ctx<'_>, id: String, version: Option<f64>| -> JsResult<EntityHandle> {
                refuse_creation_in_render(&ctx, "DockArea.new(id)")?;
                let runtime = upgrade(&create, &ctx)?;
                let skin = ScriptDockSkin::new(chrome::ScriptChrome::new(&runtime));
                let version = version
                    .map(|value| non_negative_integer(&ctx, value, "DockArea.new version"))
                    .transpose()?
                    .map(|value| {
                        usize::try_from(value).map_err(|_| {
                            Exception::throw_range(
                                &ctx,
                                "DockArea.new version exceeds this platform's index range",
                            )
                        })
                    })
                    .transpose()?;
                scope::with_current(|window, cx| {
                    runtime
                        .entities()
                        .create_dock(
                            &id,
                            version,
                            skin,
                            scope::current_application_generation(),
                            window,
                            cx,
                        )
                        .map_err(|_| entity_limit_reached(&ctx))
                })
                .ok_or_else(|| needs_call(&ctx, "DockArea.new(id)"))?
            },
        ),
    )?;

    let register = runtime.clone();
    globals.set(
        "__dock_register_panel",
        Func::from(move |ctx: Ctx<'_>, name: String, class: ViewClass| {
            upgrade(&register, &ctx)?.register_panel_class(
                &ctx,
                &name,
                ViewType::from_panel_class(class.0),
            )
        }),
    )?;

    globals.set(
        "__dock_add_panel",
        Func::from(
            |ctx: Ctx<'_>, dock: LiveDock, view: u32, options: PanelOptions| {
                dock.queue(&ctx, "add_panel(view, options)", || {
                    Ok(DockEdit::AddPanel {
                        view,
                        name: panel_name(scope::policy().application(), &options.name),
                        placement: options.placement,
                        size: options.size,
                        settings: options.settings,
                    })
                })
            },
        ),
    )?;
    globals.set(
        "__dock_remove_panel",
        Func::from(|ctx: Ctx<'_>, dock: LiveDock, panel: f64| {
            dock.queue(&ctx, "remove_panel(id)", || {
                let id = non_negative_integer(&ctx, panel, "remove_panel(id)")?;
                Ok(DockEdit::RemovePanel(PanelId::from_u64(id)))
            })
        }),
    )?;
    globals.set(
        "__dock_panels",
        Func::from(|ctx: Ctx<'_>, dock: LiveDock| {
            let listed = dock.read(&ctx, "panels()", list_panels)?;
            serde_json::to_string(&listed).map_err(|error| {
                Exception::throw_type(&ctx, &format!("could not list dock panels: {error}"))
            })
        }),
    )?;
    globals.set(
        "__dock_dump",
        Func::from(|ctx: Ctx<'_>, dock: LiveDock| {
            let state = dock.read(&ctx, "dump()", DockArea::dump)?;
            serde_json::to_string(&state).map_err(|error| {
                Exception::throw_type(&ctx, &format!("this layout has no JSON form: {error}"))
            })
        }),
    )?;
    globals.set(
        "__dock_load",
        Func::from(|ctx: Ctx<'_>, dock: LiveDock, state: Value<'_>| {
            dock.queue(&ctx, "load(state)", || {
                let state = serde_json::from_value(to_json(&ctx, &state)?).map_err(|error| {
                    Exception::throw_type(
                        &ctx,
                        &format!("this is not a layout written by dump(): {error}"),
                    )
                })?;
                Ok(DockEdit::Load(Box::new(state)))
            })
        }),
    )?;

    globals.set(
        "__dock_area_element",
        Func::from(|ctx: Ctx<'_>, dock: LiveDock| {
            dock.runtime
                .arena_mut()
                .push_dock_area(dock.handle)
                .map_err(|error| Exception::throw_type(&ctx, &error.to_string()))
        }),
    )?;

    let runtime = runtime.clone();
    globals.set(
        "__dock_content",
        Func::from(move |ctx: Ctx<'_>| -> JsResult<u32> {
            Ok(upgrade(&runtime, &ctx)?.push_component(Component::DockContent))
        }),
    )?;
    properties::install(globals)
}

struct PanelOptions {
    name: String,
    placement: DockPlacement,
    size: Option<f32>,
    settings: PanelSettings,
}

impl<'js> FromJs<'js> for PanelOptions {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let object = value.as_object().ok_or_else(|| {
            Exception::throw_type(ctx, "add_panel(view, options) expects an options object")
        })?;
        let name = object.get::<_, String>("name")?;
        if name.is_empty() {
            return Err(Exception::throw_type(
                ctx,
                "add_panel(view, options) expects a non-empty name",
            ));
        }
        let size = object.get::<_, Option<f32>>("size")?;
        if let Some(size) = size {
            finite_non_negative(ctx, size, "add_panel size")?;
        }
        Ok(Self {
            name,
            placement: placement_of(
                ctx,
                object
                    .get::<_, Option<String>>("placement")?
                    .as_deref()
                    .unwrap_or("center"),
            )?,
            size,
            settings: PanelSettings {
                closable: object.get::<_, Option<bool>>("closable")?.unwrap_or(true),
                zoomable: object.get::<_, Option<bool>>("zoomable")?.unwrap_or(true),
                visible: object.get::<_, Option<bool>>("visible")?.unwrap_or(true),
            },
        })
    }
}

fn placement_of(ctx: &Ctx<'_>, name: &str) -> JsResult<DockPlacement> {
    dock_placement(name).ok_or_else(|| {
        Exception::throw_type(
            ctx,
            &format!(
                "`{name}` is not a dock placement; expected \"center\", \"left\", \"right\" or \
                 \"bottom\""
            ),
        )
    })
}

fn finite_number(ctx: &Ctx<'_>, value: f32, api: &str) -> JsResult<()> {
    if !value.is_finite() {
        return Err(Exception::throw_type(
            ctx,
            &format!("{api} expects a finite number"),
        ));
    }
    Ok(())
}

fn finite_non_negative(ctx: &Ctx<'_>, value: f32, api: &str) -> JsResult<()> {
    finite_number(ctx, value, api)?;
    if value < 0.0 {
        return Err(Exception::throw_range(
            ctx,
            &format!("{api} expects a non-negative number"),
        ));
    }
    Ok(())
}

fn non_negative_integer(ctx: &Ctx<'_>, value: f64, api: &str) -> JsResult<u64> {
    if !value.is_finite() || value < 0.0 || value.fract() != 0.0 || value > 9_007_199_254_740_991.0
    {
        return Err(Exception::throw_type(
            ctx,
            &format!("{api} expects a whole, non-negative safe integer"),
        ));
    }
    Ok(value as u64)
}
