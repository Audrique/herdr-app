use std::rc::{Rc, Weak};

use gpui::{Axis, Pixels, Size, px, size};
use rquickjs::{
    Array, Ctx, Exception, Function, Object, Persistent, Result as JsResult, Value, function::Func,
};

use crate::{
    quickjs::{ShellRuntime, execution::values, upgrade},
    runtime::{
        scope::{self, ScopePhase},
        value::scaled_px,
    },
    view::spec::{Component, ListLayout, ListSpec, SpecId},
};

// Bound native allocations across every list in the same snapshot.
const MAX_ITEMS_PER_RENDER: usize = 1_000_000;

pub(super) fn install<'js>(globals: &Object<'js>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    for (name, layout) in [
        ("__list", ListLayout::Measured as fn(usize) -> ListLayout),
        ("__uniform_list", ListLayout::Uniform),
    ] {
        let runtime = runtime.clone();
        globals.set(
            name,
            Func::from(
                move |ctx: Ctx<'js>,
                      id: String,
                      count: f64,
                      key: Function<'js>,
                      render: Function<'js>| {
                    let (store, count) = claim(&ctx, &runtime, count)?;
                    register(&ctx, &store, id, layout(count), key, render)
                },
            ),
        )?;
    }
    for (name, axis) in [
        ("__v_virtual_list", Axis::Vertical),
        ("__h_virtual_list", Axis::Horizontal),
    ] {
        let runtime = runtime.clone();
        globals.set(
            name,
            Func::from(
                move |ctx: Ctx<'js>,
                      id: String,
                      count: f64,
                      sizes: Value<'js>,
                      key: Function<'js>,
                      render: Function<'js>| {
                    let sizes = check_sizes(&ctx, count, sizes)?;
                    let (store, count) = claim(&ctx, &runtime, count)?;
                    let sizes = Rc::new(size_table(&ctx, axis, count, sizes)?);
                    register(
                        &ctx,
                        &store,
                        id,
                        ListLayout::Virtual { axis, sizes },
                        key,
                        render,
                    )
                },
            ),
        )?;
    }
    Ok(())
}

enum Extents<'js> {
    Fixed(f64),
    PerItem(Array<'js>),
}

fn check_sizes<'js>(ctx: &Ctx<'js>, count: f64, sizes: Value<'js>) -> JsResult<Extents<'js>> {
    if let Some(value) = sizes.as_number() {
        return Ok(Extents::Fixed(value));
    }
    let array = sizes.into_array().ok_or_else(|| {
        Exception::throw_type(ctx, "item_sizes must be a number or an array of numbers")
    })?;
    let length = values::array_len_named(ctx, &array, "item_sizes")?;
    if length as f64 != count {
        return Err(Exception::throw_type(
            ctx,
            &format!(
                "received {length} item sizes for {count} items, expected one number or one per item"
            ),
        ));
    }
    Ok(Extents::PerItem(array))
}

fn claim(
    ctx: &Ctx<'_>,
    runtime: &Weak<ShellRuntime>,
    count: f64,
) -> JsResult<(Rc<ShellRuntime>, usize)> {
    // At layout time the generation that would own these callbacks is closed.
    if scope::current_phase() == Some(ScopePhase::Layout) {
        return Err(Exception::throw_type(
            ctx,
            "a list cannot be built from inside another list's item renderer. Describe it from render() instead",
        ));
    }
    if count.fract() != 0.0 || count < 0.0 {
        return Err(Exception::throw_type(
            ctx,
            "item_count must be a non-negative integer",
        ));
    }
    let count = count as usize;
    let store = upgrade(runtime, ctx)?;
    if !store
        .arena
        .borrow_mut()
        .claim_virtual_items(count, MAX_ITEMS_PER_RENDER)
    {
        return Err(Exception::throw_type(
            ctx,
            &format!(
                "the lists in one render may describe at most {MAX_ITEMS_PER_RENDER} items in total"
            ),
        ));
    }
    Ok((store, count))
}

fn register<'js>(
    ctx: &Ctx<'js>,
    store: &ShellRuntime,
    id: String,
    layout: ListLayout,
    key: Function<'js>,
    render: Function<'js>,
) -> JsResult<SpecId> {
    let list = ListSpec {
        id: id.into(),
        layout,
        get_key: store.record_handler(ctx, "get_key", Persistent::save(ctx, key))?,
        render_items: store.record_handler(ctx, "render_items", Persistent::save(ctx, render))?,
    };
    Ok(store.push_node(Component::List(Rc::new(list))))
}

fn size_table(
    ctx: &Ctx<'_>,
    axis: Axis,
    count: usize,
    sizes: Extents<'_>,
) -> JsResult<Vec<Size<Pixels>>> {
    // GPUI measures the cross axis itself and sums the extents in native pixels.
    let mut total = 0.0_f32;
    let mut extent = |value: f64, n: usize| {
        let pixels = scaled_px(value as f32);
        total += f32::from(pixels) * n as f32;
        if value < 0.0 || !total.is_finite() {
            return Err(Exception::throw_range(
                ctx,
                "list sizes and their total must be finite, non-negative pixel lengths",
            ));
        }
        Ok(match axis {
            Axis::Vertical => size(px(0.), pixels),
            Axis::Horizontal => size(pixels, px(0.)),
        })
    };
    let mut table = Vec::new();
    table.try_reserve_exact(count).map_err(|_| {
        Exception::throw_range(
            ctx,
            "the virtual list's native size table could not be allocated",
        )
    })?;
    match sizes {
        Extents::Fixed(value) => table.resize(count, extent(value, count)?),
        Extents::PerItem(array) => {
            for index in 0..count {
                table.push(extent(array.get(index)?, 1)?);
            }
        }
    }
    Ok(table)
}
