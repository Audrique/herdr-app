use super::{Access, flag, grant, message, tasks};
use rquickjs::{
    Ctx, IntoJs, Object, Promise, Result as JsResult, Value,
    function::{Func, Opt},
};
use std::path::Path;

const MAX_READDIR_ENTRIES: usize = 10_000;
const MAX_READDIR_NAME_BYTES: usize = 1024 * 1024;

pub(super) fn read<'js>(
    ctx: Ctx<'js>,
    path: String,
    options: Opt<Value<'js>>,
) -> JsResult<Promise<'js>> {
    let with_file_types = flag(&ctx, "fs.readdir", options, "withFileTypes")?;
    let grant = grant(&ctx, &path, Access::Read)?;
    let name = grant.describe();
    let (dir, relative) = grant.into_parts();

    tasks::blocking(&ctx, "fs.readdir(path)", move || {
        let entries = read_dir(&dir, &relative).map_err(|error| message("list", &name, &error))?;
        if with_file_types {
            Ok(DirectoryListing::Entries(entries))
        } else {
            Ok(DirectoryListing::Names(
                entries.into_iter().map(|entry| entry.name).collect(),
            ))
        }
    })
}

struct Dirent {
    name: String,
    is_dir: bool,
}

impl<'js> IntoJs<'js> for Dirent {
    fn into_js(self, ctx: &Ctx<'js>) -> JsResult<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("name", self.name)?;
        let is_dir = self.is_dir;
        object.set("isDirectory", Func::from(move || is_dir))?;
        Ok(object.into_value())
    }
}

enum DirectoryListing {
    Names(Vec<String>),
    Entries(Vec<Dirent>),
}

impl<'js> IntoJs<'js> for DirectoryListing {
    fn into_js(self, ctx: &Ctx<'js>) -> JsResult<Value<'js>> {
        match self {
            Self::Names(names) => names.into_js(ctx),
            Self::Entries(entries) => entries.into_js(ctx),
        }
    }
}

/// Sorted by name, so a script that renders a listing does not have to sort it
/// and does not inherit the filesystem's arbitrary order.
fn read_dir(dir: &cap_std::fs::Dir, path: &Path) -> std::io::Result<Vec<Dirent>> {
    let mut entries = Vec::new();
    let mut name_bytes = 0;
    for entry in dir.read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        name_bytes += name.len();
        check_readdir_budget(entries.len(), name_bytes)?;
        entries.push(Dirent {
            name,
            is_dir: entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false),
        });
    }
    entries.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(entries)
}

fn check_readdir_budget(entries: usize, name_bytes: usize) -> std::io::Result<()> {
    if entries == MAX_READDIR_ENTRIES || name_bytes > MAX_READDIR_NAME_BYTES {
        return Err(std::io::Error::other(format!(
            "directory exceeded the {MAX_READDIR_ENTRIES}-entry or \
             {MAX_READDIR_NAME_BYTES}-name-byte fs.readdir limit"
        )));
    }
    Ok(())
}

#[test]
fn readdir_budget_rejects_entry_and_name_aggregate_overflow() {
    let entry_error =
        check_readdir_budget(MAX_READDIR_ENTRIES, 1).expect_err("entry limit must reject");
    assert!(entry_error.to_string().contains("entry"));

    let name_error = check_readdir_budget(0, MAX_READDIR_NAME_BYTES + 1)
        .expect_err("name-byte limit must reject");
    assert!(name_error.to_string().contains("name-byte"));
}
