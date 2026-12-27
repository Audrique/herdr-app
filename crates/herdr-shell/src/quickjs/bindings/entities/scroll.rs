use crate::quickjs::ShellRuntime;
use crate::runtime::entities::EntityHandle;
use crate::runtime::scope;
use gpui::ScrollStrategy;
use gpui_base::{ScrollbarHandle, VirtualListScrollHandle};
use rquickjs::{Ctx, Exception, Object, Result as JsResult, function::Func};
use std::rc::Weak;

use super::{entity_limit_reached, refuse_creation_in_render, upgrade};

pub(super) fn install(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    let create_scroll = runtime.clone();
    globals.set(
        "__scroll_new",
        Func::from(move |ctx: Ctx<'_>| -> JsResult<EntityHandle> {
            refuse_creation_in_render(&ctx, "ScrollHandle.new()")?;
            upgrade(&create_scroll, &ctx)?
                .entities()
                .create_scroll(scope::current_application_generation())
                .map_err(|_| entity_limit_reached(&ctx))
        }),
    )?;
    let scroll_to_item = runtime.clone();
    globals.set(
        "__scroll_to_item",
        Func::from(
            move |ctx: Ctx<'_>,
                  handle: EntityHandle,
                  index: usize,
                  offset: Option<f32>|
                  -> JsResult<()> {
                let scroll = upgrade(&scroll_to_item, &ctx)?
                    .entities()
                    .scroll(handle)
                    .ok_or_else(|| {
                        Exception::throw_type(&ctx, "this scroll handle has been released")
                    })?;
                if offset.is_some_and(|value| !value.is_finite()) {
                    return Err(Exception::throw_range(&ctx, "invalid scroll offset"));
                }
                scroll.request(index, offset);
                Ok(())
            },
        ),
    )?;

    let list_position = runtime.clone();
    globals.set(
        "__list_position",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle, item: Option<usize>| -> JsResult<Vec<f64>> {
                let runtime = upgrade(&list_position, &ctx)?;
                let entities = runtime.entities();
                let Some(scroll) = entities.scroll(handle) else {
                    return Err(Exception::throw_type(
                        &ctx,
                        "this scroll handle has been released",
                    ));
                };
                let Some((_, scale)) = entities.scroll_geometry(handle) else {
                    return Ok(Vec::new());
                };
                Ok(match scroll.list_position(item, scale.get()) {
                    Some((index, offset, height)) => vec![index as f64, offset, height],
                    None => Vec::new(),
                })
            },
        ),
    )?;

    let create_virtual_scroll = runtime.clone();
    globals.set(
        "__virtual_scroll_new",
        Func::from(move |ctx: Ctx<'_>| -> JsResult<EntityHandle> {
            refuse_creation_in_render(&ctx, "VirtualListScrollHandle.new()")?;
            let store = upgrade(&create_virtual_scroll, &ctx)?;
            store
                .entities()
                .create_virtual_scroll(scope::current_application_generation())
                .map_err(|_| entity_limit_reached(&ctx))
        }),
    )?;

    let scroll_to_item = runtime.clone();
    globals.set(
        "__virtual_scroll_to_item",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle, index: usize, strategy: String| {
                let scroll = live_virtual_scroll(&ctx, &scroll_to_item, handle)?;
                let strategy = match strategy.as_str() {
                    "center" => ScrollStrategy::Center,
                    "top" => ScrollStrategy::Top,
                    other => {
                        return Err(Exception::throw_type(
                            &ctx,
                            &format!("unknown scroll strategy `{other}`; expected top or center"),
                        ));
                    }
                };
                // Recorded, not performed: the list is the only thing that
                // knows where item `index` is, and it finds out during its next
                // prepaint. Nothing here needs a live host call for that
                // reason — the request outlives this one.
                scroll.scroll_to_item(index, strategy);
                Ok(())
            },
        ),
    )?;

    let scroll_to_bottom = runtime.clone();
    globals.set(
        "__virtual_scroll_to_bottom",
        Func::from(move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<()> {
            live_virtual_scroll(&ctx, &scroll_to_bottom, handle)?.scroll_to_bottom();
            Ok(())
        }),
    )?;

    // HERDR: where a scroll area is, read back by the script. Either kind of
    // handle; pairs of scalars, shaped into objects by the prelude. Offsets
    // count up from the start (GPUI's count down), in the pixels a script
    // writes, so they compare with its own row heights at any zoom.
    let offset = runtime.clone();
    globals.set(
        "__scroll_offset",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<Vec<f64>> {
                read_scroll(&ctx, &offset, handle, |scroll, scale| {
                    let offset = scroll.offset();
                    vec![scrolled(offset.x, scale), scrolled(offset.y, scale)]
                })
            },
        ),
    )?;
    let content_size = runtime.clone();
    globals.set(
        "__scroll_content_size",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<Vec<f64>> {
                read_scroll(&ctx, &content_size, handle, |scroll, scale| {
                    let size = scroll.content_size();
                    vec![
                        crate::runtime::value::script_px(size.width, scale),
                        crate::runtime::value::script_px(size.height, scale),
                    ]
                })
            },
        ),
    )?;
    let viewport_size = runtime.clone();
    globals.set(
        "__scroll_viewport_size",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle| -> JsResult<Vec<f64>> {
                read_scroll(&ctx, &viewport_size, handle, |scroll, scale| {
                    let size = scroll.viewport_bounds().size;
                    vec![
                        crate::runtime::value::script_px(size.width, scale),
                        crate::runtime::value::script_px(size.height, scale),
                    ]
                })
            },
        ),
    )?;

    Ok(())
}

fn live_virtual_scroll(
    ctx: &Ctx<'_>,
    runtime: &Weak<ShellRuntime>,
    handle: EntityHandle,
) -> JsResult<VirtualListScrollHandle> {
    upgrade(runtime, ctx)?
        .entities()
        .virtual_scroll(handle)
        .ok_or_else(|| Exception::throw_type(ctx, "this scroll handle has been released"))
}

// HERDR: reads the position behind a `ScrollHandle` or a `VirtualListScrollHandle`.
fn read_scroll<R>(
    ctx: &Ctx<'_>,
    runtime: &Weak<ShellRuntime>,
    handle: EntityHandle,
    read: impl FnOnce(&dyn ScrollbarHandle, f32) -> R,
) -> JsResult<R> {
    let runtime = upgrade(runtime, ctx)?;
    let entities = runtime.entities();
    let (scroll, scale) = entities
        .scroll_geometry(handle)
        .ok_or_else(|| Exception::throw_type(ctx, "this scroll handle has been released"))?;
    Ok(read(scroll, scale.get()))
}

// GPUI's offset falls below zero as the content scrolls; a script reads
// how far it has scrolled. Never negative, an overscroll included.
fn scrolled(offset: gpui::Pixels, scale: f32) -> f64 {
    (0. - crate::runtime::value::script_px(offset, scale)).max(0.)
}
