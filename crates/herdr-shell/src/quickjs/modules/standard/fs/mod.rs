//! Validate options and resolve the caller's grant before spawning I/O.
//! Workers receive an open directory and a relative path, never ambient access.
mod files;
mod listing;
#[cfg(test)]
mod tests;

use crate::{
    host::capability::{Access, CapabilityError, Grant},
    quickjs::execution::tasks,
    runtime::scope,
};
use rquickjs::{
    Ctx, Exception, FromJs, Object, Promise, Result as JsResult, Value,
    function::{Func, Opt},
};
use std::path::Path;

pub(super) struct Files;
impl super::Namespace for Files {
    const NAMED: &[&str] = &[
        "readFile",
        "writeFile",
        "readdir",
        "exists",
        "unlink",
        "rmdir",
        "mkdir",
    ];
    fn object<'js>(ctx: &Ctx<'js>) -> JsResult<Object<'js>> {
        let fs = Object::new(ctx.clone())?;
        fs.set("readFile", Func::from(files::read))?;
        fs.set("writeFile", Func::from(files::write))?;
        fs.set("readdir", Func::from(listing::read))?;
        fs.set("exists", Func::from(exists))?;
        fs.set("unlink", Func::from(unlink))?;
        fs.set("rmdir", Func::from(rmdir))?;
        fs.set("mkdir", Func::from(mkdir))?;
        Ok(fs)
    }
}

fn grant(ctx: &Ctx<'_>, path: &str, access: Access) -> JsResult<Grant> {
    scope::policy()
        .capabilities()
        .open(Path::new(path), access)
        .map_err(|error| Exception::throw_type(ctx, &denial(&error)))
}

fn denial(error: &CapabilityError) -> String {
    match error {
        CapabilityError::OutsideRoots { access, .. } => format!(
            "{error}; add its directory to capabilities.fs.{} in the manifest",
            access_key(*access)
        ),
        other => other.to_string(),
    }
}

fn access_key(access: Access) -> &'static str {
    match access {
        Access::Read => "read",
        Access::Write => "write",
    }
}

fn message(verb: &str, name: &str, error: &std::io::Error) -> String {
    format!("cannot {verb} `{name}`: {error}")
}

fn option<'js, T: FromJs<'js>>(
    ctx: &Ctx<'js>,
    api: &str,
    value: Value<'js>,
    expected: &str,
) -> JsResult<T> {
    let Some(options) = value.into_object() else {
        return Err(Exception::throw_type(
            ctx,
            &format!("{api} expects an options object with {expected}"),
        ));
    };
    for key in options.keys::<String>() {
        let key = key?;
        if key != expected {
            return Err(Exception::throw_type(
                ctx,
                &format!("unknown {api} option `{key}`, expected {expected}"),
            ));
        }
    }
    options.get(expected)
}

fn flag<'js>(ctx: &Ctx<'js>, api: &str, options: Opt<Value<'js>>, name: &str) -> JsResult<bool> {
    let Some(value) = options
        .0
        .filter(|value| !value.is_undefined() && !value.is_null())
    else {
        return Ok(false);
    };
    Ok(option::<Option<bool>>(ctx, api, value, name)?.unwrap_or(false))
}

// A denied path must throw, even for an existence check.
fn exists<'js>(ctx: Ctx<'js>, path: String) -> JsResult<Promise<'js>> {
    let grant = grant(&ctx, &path, Access::Read)?;
    let (dir, relative) = grant.into_parts();

    tasks::blocking(&ctx, "fs.exists(path)", move || {
        Ok(dir.try_exists(&relative).unwrap_or(false))
    })
}

fn unlink<'js>(ctx: Ctx<'js>, path: String) -> JsResult<Promise<'js>> {
    change(&ctx, "fs.unlink(path)", &path, "remove", |dir, path| {
        dir.remove_file(path)
    })
}

// Never recurse when deleting a directory.
fn rmdir<'js>(ctx: Ctx<'js>, path: String) -> JsResult<Promise<'js>> {
    change(&ctx, "fs.rmdir(path)", &path, "remove", |dir, path| {
        dir.remove_dir(path)
    })
}

fn mkdir<'js>(ctx: Ctx<'js>, path: String, options: Opt<Value<'js>>) -> JsResult<Promise<'js>> {
    let recursive = flag(&ctx, "fs.mkdir", options, "recursive")?;
    change(
        &ctx,
        "fs.mkdir(path, options)",
        &path,
        "create",
        move |dir, path| {
            if recursive {
                dir.create_dir_all(path)
            } else {
                dir.create_dir(path)
            }
        },
    )
}

fn change<'js>(
    ctx: &Ctx<'js>,
    api: &'static str,
    path: &str,
    verb: &'static str,
    operation: impl FnOnce(&cap_std::fs::Dir, &Path) -> std::io::Result<()> + Send + 'static,
) -> JsResult<Promise<'js>> {
    let grant = grant(ctx, path, Access::Write)?;
    let name = grant.describe();
    let (dir, relative) = grant.into_parts();
    tasks::blocking(ctx, api, move || {
        operation(&dir, &relative).map_err(|error| message(verb, &name, &error))
    })
}
