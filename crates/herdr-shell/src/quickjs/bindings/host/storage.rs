//! Reads stay in memory, even in render. A session cache has no writer.
//! A local write retains only its cache while the mod can reload or close.
use rquickjs::{Ctx, Exception, Promise, Result as JsResult, function::Func};
use serde_json::Value as Json;

use crate::{
    host::{
        capability::CapabilityError,
        policy::{ModCache, SharedCache},
    },
    quickjs::execution::tasks,
    runtime::scope,
};

fn storage(ctx: &Ctx<'_>, session: bool) -> JsResult<SharedCache> {
    let policy = scope::policy();
    if session {
        return Ok(policy.session_storage());
    }
    if !policy.capabilities().has_storage() {
        return Err(Exception::throw_type(
            ctx,
            &CapabilityError::StorageDenied.to_string(),
        ));
    }
    policy.local_storage().ok_or_else(|| {
        Exception::throw_message(
            ctx,
            "localStorage has no backing file. Set a storage path on the mount policy.",
        )
    })
}

fn drive(host: &tasks::Host, store: SharedCache) {
    let Some(write) = store.borrow_mut().begin_write() else {
        return;
    };
    let work = write.clone();
    let next = host.clone();
    host.run_blocking(
        move || work.persist(),
        move |result| {
            if let Err(error) = &result {
                tracing::error!("the store could not be written: {error}");
            }
            let waiters = store.borrow_mut().finish_write(&write, result.is_ok());
            // Settling a waiter can immediately write to the same cache.
            for settle in waiters {
                settle(result.clone());
            }
            drive(&next, store);
        },
    );
}

fn flush<'js>(ctx: Ctx<'js>, session: bool) -> JsResult<Promise<'js>> {
    let store = storage(&ctx, session)?;
    let (promise, resolve, reject) = ctx.promise()?;
    let host = {
        let mut cache = store.borrow_mut();
        let Some(wait) = cache
            .flush()
            .map_err(|error| Exception::throw_message(&ctx, &error))?
        else {
            // A clean store resolves in this JS call. Re-entering the window
            // from a deferred callback would lose the resolution.
            resolve.call::<_, ()>(())?;
            return Ok(promise);
        };
        let host = tasks::Host::capture(&ctx, "localStorage.flush()")?;
        wait(Box::new(host.deferred(
            &ctx,
            "localStorage.flush()",
            resolve,
            reject,
        )?));
        host
    };
    drive(&host, store);
    Ok(promise)
}

fn mutate(
    ctx: &Ctx<'_>,
    session: bool,
    change: impl FnOnce(&mut ModCache) -> Result<(), String>,
) -> JsResult<()> {
    let store = storage(ctx, session)?;
    let host = (!session && scope::current_generation().is_some())
        .then(|| tasks::Host::capture(ctx, "localStorage"))
        .transpose()?;
    change(&mut store.borrow_mut()).map_err(|error| Exception::throw_message(ctx, &error))?;
    if let Some(host) = host {
        drive(&host, store);
    }
    Ok(())
}

fn read<T>(
    ctx: &Ctx<'_>,
    session: bool,
    get: impl FnOnce(&serde_json::Map<String, Json>) -> T,
) -> JsResult<T> {
    storage(ctx, session)?
        .borrow()
        .values()
        .map(get)
        .map_err(|error| Exception::throw_message(ctx, &error))
}

pub(super) fn install(ctx: &Ctx<'_>) -> JsResult<()> {
    let globals = ctx.globals();
    globals.set(
        "__storage_get",
        Func::from(|ctx: Ctx<'_>, session: bool, key: String| {
            read(&ctx, session, |values| values.get(&key).map(text_of))
        }),
    )?;
    globals.set(
        "__storage_set",
        Func::from(|ctx: Ctx<'_>, session: bool, key: String, value: String| {
            mutate(&ctx, session, |store| store.set(key, Json::String(value)))
        }),
    )?;
    globals.set(
        "__storage_remove",
        Func::from(|ctx: Ctx<'_>, session: bool, key: String| {
            mutate(&ctx, session, |store| store.remove(&key))
        }),
    )?;
    globals.set(
        "__storage_clear",
        Func::from(|ctx: Ctx<'_>, session: bool| mutate(&ctx, session, |store| store.clear())),
    )?;
    globals.set(
        "__storage_length",
        Func::from(|ctx: Ctx<'_>, session: bool| read(&ctx, session, serde_json::Map::len)),
    )?;
    globals.set(
        "__storage_key",
        Func::from(|ctx: Ctx<'_>, session: bool, index: usize| {
            read(&ctx, session, |values| values.keys().nth(index).cloned())
        }),
    )?;
    globals.set("__storage_flush", Func::from(flush))
}

// Some personal stores predate the string-only Web Storage API.
fn text_of(value: &Json) -> String {
    match value {
        Json::String(text) => text.clone(),
        other => other.to_string(),
    }
}
