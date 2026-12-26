use crate::quickjs::modules::host as host_modules;
use crate::quickjs::{ShellRuntime, upgrade};
use crate::runtime::scope::ScopePhase;
use crate::runtime::{CallbackEntry, scope};
use crate::view::spec::{CallbackId, Component, SpecId};
use rquickjs::function::Func;
use rquickjs::{Ctx, Exception, FromJs, Function, Object, Persistent, Result as JsResult, Value};
use std::rc::{Rc, Weak};

/// How far apart a virtualized list's items are: `number | number[]`.
///
/// Two forms rather than base's one vector, because the length of that vector
/// is also the item count — so mirroring it literally would put one number per
/// row across the language boundary on every script render. A hundred thousand
/// rows of a fixed height is one number here.
enum ItemExtents {
    Uniform(f64),
    PerItem(Vec<f64>),
}

impl<'js> FromJs<'js> for ItemExtents {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        if let Some(uniform) = value.as_number() {
            return Ok(Self::Uniform(uniform));
        }
        let items = value.as_array().ok_or_else(|| {
            Exception::throw_type(ctx, "item_sizes must be a number or an array of numbers")
        })?;
        let length = host_modules::bridge_array_len(ctx, items).map_err(|_| {
            Exception::throw_range(
                ctx,
                &format!(
                    "item_sizes may contain at most {} entries",
                    host_modules::MAX_BRIDGE_ARRAY_ITEMS
                ),
            )
        })?;
        let mut extents = Vec::new();
        extents.try_reserve_exact(length).map_err(|_| {
            Exception::throw_range(ctx, "the item_sizes array could not be allocated")
        })?;
        for extent in items.iter::<f64>() {
            extents.push(extent?);
        }
        Ok(Self::PerItem(extents))
    }
}

/// A script function taken as a constructor argument, saved on the way in.
///
/// Persisted inside `FromJs` for the reason [`Arguments`] gives: a closure
/// cannot unify the `Ctx<'js>` it takes with a borrowed value of the same
/// lifetime, so the crossing happens where both are still one lifetime.
struct ItemRenderer(Persistent<Function<'static>>);

impl<'js> FromJs<'js> for ItemRenderer {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let function = value.as_function().ok_or_else(|| {
            Exception::throw_type(
                ctx,
                "a virtual list needs a render function; it is called with the visible range,                  not once per item",
            )
        })?;
        Ok(Self(Persistent::save(ctx, function.clone())))
    }
}

/// A script function resolving one stable string key from a current index.
struct ItemKeyResolver(Persistent<Function<'static>>);

impl<'js> FromJs<'js> for ItemKeyResolver {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let function = value.as_function().ok_or_else(|| {
            Exception::throw_type(
                ctx,
                "a virtual list needs get_key(index) to return each item's stable string key",
            )
        })?;
        Ok(Self(Persistent::save(ctx, function.clone())))
    }
}

/// The aggregate item count whose native extent vectors one render may own.
///
/// Base wants one `Size` per item and the vector is built here, so a count the
/// script fat-fingered — a byte offset, a timestamp — would be an allocation
/// measured in gigabytes before anything else had a chance to notice. This is
/// shared across every list in the description so several individually valid
/// lists cannot bypass it.
const MAX_VIRTUAL_ITEMS_PER_RENDER: usize = 1_000_000;

/// The guard both lazy-list constructors run before they allocate anything.
///
/// The phase check is why an item renderer cannot build a list: callbacks
/// belong to the snapshot that registered them, and by the time a renderer
/// runs that generation is closed, so a callback pushed there is one no lookup
/// could ever match. The budget claim has to come before the size table,
/// because a count the script fat-fingered is an allocation measured in
/// gigabytes.
fn guard_lazy_list(
    ctx: &Ctx<'_>,
    runtime: &Weak<ShellRuntime>,
    count: usize,
) -> JsResult<Rc<ShellRuntime>> {
    if scope::current_phase() == Some(ScopePhase::Layout) {
        return Err(Exception::throw_type(
            ctx,
            "a list cannot be built from inside another list's item renderer: its own \
             renderer would belong to no render pass and would never be called. Describe \
             the nested list from the view's render() instead",
        ));
    }
    let store = upgrade(runtime, ctx)?;
    if !store
        .arena
        .borrow_mut()
        .claim_virtual_items(count, MAX_VIRTUAL_ITEMS_PER_RENDER)
    {
        return Err(Exception::throw_type(
            ctx,
            &format!(
                "the lists in one render may describe at most \
                 {MAX_VIRTUAL_ITEMS_PER_RENDER} items in total"
            ),
        ));
    }
    Ok(store)
}

/// Files a lazy list's two script functions against the open generation.
fn register_item_callbacks(
    store: &Rc<ShellRuntime>,
    get_key: ItemKeyResolver,
    render: ItemRenderer,
) -> (CallbackId, CallbackId) {
    let entry = |value| {
        store.callbacks.borrow_mut().push(CallbackEntry {
            value,
            view: scope::current_view().map(|view| view.downgrade()),
            application: scope::current_application_generation(),
            registered_in: scope::current_generation(),
        })
    };
    (entry(get_key.0), entry(render.0))
}

/// `v_virtual_list` and `h_virtual_list`.
///
/// The item renderer is registered as an ordinary callback, so it belongs to
/// the snapshot being built and is retired with it. That is also why it cannot
/// be registered from inside another item renderer: by then the generation that
/// would own it has been committed, and a callback pushed with no open
/// generation is one no lookup can ever match.
pub(in crate::quickjs) fn virtual_list_constructor(
    globals: &Object<'_>,
    name: &str,
    runtime: Weak<ShellRuntime>,
    axis: gpui::Axis,
) -> JsResult<()> {
    globals.set(
        name,
        Func::from(
            move |ctx: Ctx<'_>,
                  id: String,
                  count: usize,
                  extents: ItemExtents,
                  get_key: ItemKeyResolver,
                  render: ItemRenderer|
                  -> JsResult<SpecId> {
                let store = guard_lazy_list(&ctx, &runtime, count)?;

                let extent = |value: f64| -> JsResult<gpui::Size<gpui::Pixels>> {
                    if !value.is_finite() || value < 0.0 {
                        return Err(Exception::throw_type(
                            &ctx,
                            "every item size must be a finite, non-negative number of pixels",
                        ));
                    }
                    // Only the extent along the list's own axis is read; the
                    // other is inferred by measuring one item. Writing zero
                    // there says so, rather than inventing a number base would
                    // ignore.
                    let extent = crate::runtime::value::scaled_px(value as f32);
                    Ok(match axis {
                        gpui::Axis::Vertical => gpui::size(gpui::px(0.), extent),
                        gpui::Axis::Horizontal => gpui::size(extent, gpui::px(0.)),
                    })
                };

                let reserve = |values: &mut Vec<gpui::Size<gpui::Pixels>>| {
                    values.try_reserve_exact(count).map_err(|_| {
                        Exception::throw_range(
                            &ctx,
                            "the virtual list's native size table could not be allocated",
                        )
                    })
                };
                let sizes = match extents {
                    ItemExtents::Uniform(value) => {
                        let value = extent(value)?;
                        let mut values = Vec::new();
                        reserve(&mut values)?;
                        values.resize(count, value);
                        values
                    }
                    ItemExtents::PerItem(values) => {
                        if values.len() != count {
                            return Err(Exception::throw_type(
                                &ctx,
                                &format!(
                                    "this list was given {} item sizes for {count} items; pass                                      one number for a uniform extent, or one per item",
                                    values.len()
                                ),
                            ));
                        }
                        let mut extents = Vec::new();
                        reserve(&mut extents)?;
                        for value in values {
                            extents.push(extent(value)?);
                        }
                        extents
                    }
                };

                let (get_key, callback) = register_item_callbacks(&store, get_key, render);
                Ok(store.push_node(Component::VirtualList(Rc::new(
                    crate::view::spec::VirtualListSpec::new(
                        id,
                        axis,
                        Rc::new(sizes),
                        get_key,
                        callback,
                    ),
                ))))
            },
        ),
    )
}

/// `list` and `uniform_list`.
///
/// The same registration as a virtual list's, and confined for the same
/// reasons: the renderer belongs to the snapshot being built, and cannot be
/// registered from inside another list's item renderer. The item budget is
/// claimed too, because `gpui::list` keeps one entry per item whether or not
/// the item is ever drawn.
pub(in crate::quickjs) fn list_constructor(
    globals: &Object<'_>,
    name: &str,
    runtime: Weak<ShellRuntime>,
    kind: crate::view::spec::ListKind,
) -> JsResult<()> {
    globals.set(
        name,
        Func::from(
            move |ctx: Ctx<'_>,
                  id: String,
                  count: usize,
                  get_key: ItemKeyResolver,
                  render: ItemRenderer|
                  -> JsResult<SpecId> {
                let store = guard_lazy_list(&ctx, &runtime, count)?;

                let (get_key, callback) = register_item_callbacks(&store, get_key, render);
                Ok(
                    store.push_node(Component::List(Rc::new(crate::view::spec::ListSpec::new(
                        id, kind, count, get_key, callback,
                    )))),
                )
            },
        ),
    )
}
