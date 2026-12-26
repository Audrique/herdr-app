use crate::quickjs::{ShellRuntime, upgrade};
use crate::view::spec::{Component, SpecId};
use rquickjs::function::Func;
use rquickjs::{Array, Ctx, Exception, Object, Result as JsResult};
use std::rc::Weak;

pub(in crate::quickjs) fn constructor(
    globals: &Object<'_>,
    name: &str,
    runtime: Weak<ShellRuntime>,
    build: fn() -> Component,
) -> JsResult<()> {
    globals.set(
        name,
        Func::from(move |ctx: Ctx<'_>| -> JsResult<SpecId> {
            Ok(upgrade(&runtime, &ctx)?.push_node(build()))
        }),
    )
}

pub(in crate::quickjs) fn text_constructor(
    globals: &Object<'_>,
    name: &str,
    runtime: Weak<ShellRuntime>,
    build: fn(String) -> Component,
) -> JsResult<()> {
    globals.set(
        name,
        Func::from(move |ctx: Ctx<'_>, value: String| -> JsResult<SpecId> {
            Ok(upgrade(&runtime, &ctx)?.push_node(build(value)))
        }),
    )
}

/// A constructor whose second argument is a one-based accessibility index.
///
/// `TableRow::new(id, row_index)` and the two cell types take their index in
/// the constructor rather than through a builder, because a cell that does not
/// know its column is not merely unstyled — it announces itself in the wrong
/// place. The script side refuses anything that is not a whole number of at
/// least one, so the cast here cannot quietly floor a fraction into a
/// plausible-looking index.
pub(in crate::quickjs) fn indexed_constructor(
    globals: &Object<'_>,
    name: &str,
    runtime: Weak<ShellRuntime>,
    build: fn(String, usize) -> Component,
) -> JsResult<()> {
    globals.set(
        name,
        Func::from(
            move |ctx: Ctx<'_>, value: String, index: usize| -> JsResult<SpecId> {
                Ok(upgrade(&runtime, &ctx)?.push_node(build(value, index)))
            },
        ),
    )
}

/// `pagination_items(current, total, visible)`.
///
/// A plain calculation rather than a component: what it answers is which page
/// numbers to draw and where the gaps fall, and the buttons themselves are the
/// script's. Legal from `render`, because that is where a script builds them.
pub(in crate::quickjs) fn pagination_items<'js>(
    ctx: Ctx<'js>,
    current_page: f64,
    total_pages: f64,
    visible_pages: f64,
) -> JsResult<Array<'js>> {
    let clamp = |value: f64| -> JsResult<usize> {
        if !value.is_finite() || value < 0.0 {
            return Err(Exception::throw_type(
                &ctx,
                "pagination_items(current_page, total_pages, visible_pages?) expects \
                 non-negative numbers",
            ));
        }
        Ok(value as usize)
    };
    let items = gpui_base::PaginationState::new(clamp(current_page)?, clamp(total_pages)?)
        .visible_pages(clamp(visible_pages)?)
        .items();

    let out = Array::new(ctx.clone())?;
    for (index, item) in items.into_iter().enumerate() {
        let object = Object::new(ctx.clone())?;
        match item {
            gpui_base::PaginationItem::Page(page) => object.set("page", page as u32)?,
            // Base's range is half-open; a script showing "pages 4–8" wants
            // the last page the gap covers, not the one after it.
            gpui_base::PaginationItem::Ellipsis(range) => {
                let bounds = Array::new(ctx.clone())?;
                bounds.set(0, range.start as u32)?;
                bounds.set(1, range.end.saturating_sub(1) as u32)?;
                object.set("ellipsis", bounds)?;
            }
        }
        out.set(index, object)?;
    }
    Ok(out)
}
