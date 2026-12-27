use super::{Access, grant, message, option, tasks};
use rquickjs::{
    Ctx, Exception, FromJs, IntoJs, Promise, Result as JsResult, TypedArray, Value, function::Opt,
};

const MAX_READ_BYTES: u64 = 64 * 1024 * 1024;
const MAX_WRITE_BYTES: usize = 8 * 1024 * 1024;

pub(super) fn read<'js>(
    ctx: Ctx<'js>,
    path: String,
    encoding: Opt<Value<'js>>,
) -> JsResult<Promise<'js>> {
    let encoding = ReadEncoding::from_value(&ctx, encoding.0)?;
    let grant = grant(&ctx, &path, Access::Read)?;
    let name = grant.describe();
    let (dir, relative) = grant.into_parts();

    tasks::blocking(&ctx, "fs.readFile(path)", move || {
        use std::io::Read as _;

        // One open through the granted directory, then everything on the handle
        // it returns. Asking a *path* for a size and then asking it again for
        // the bytes is two resolutions, and nothing says they name the same
        // inode.
        let mut file = dir
            .open(&relative)
            .map_err(|error| message("read", &name, &error))?;
        let size = file
            .metadata()
            .map(|metadata| metadata.len())
            .map_err(|error| message("read", &name, &error))?;
        if size > MAX_READ_BYTES {
            return Err(too_large(&name, size));
        }

        // Bounded by the ceiling rather than by the size just read, so a file
        // that grows between the two is truncated at the limit instead of being
        // allowed past it.
        let mut bytes = Vec::with_capacity(size as usize);
        file.by_ref()
            .take(MAX_READ_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| message("read", &name, &error))?;
        if bytes.len() as u64 > MAX_READ_BYTES {
            return Err(too_large(&name, bytes.len() as u64));
        }
        match encoding {
            ReadEncoding::Bytes => Ok(FileContents::Bytes(bytes)),
            ReadEncoding::Utf8 => String::from_utf8(bytes)
                .map(FileContents::Text)
                .map_err(|error| format!("cannot decode `{name}` as UTF-8: {error}")),
        }
    })
}

pub(super) fn write<'js>(
    ctx: Ctx<'js>,
    path: String,
    contents: Value<'js>,
) -> JsResult<Promise<'js>> {
    let contents = if contents.is_string() {
        String::from_js(&ctx, contents)?.into_bytes()
    } else {
        let bytes = TypedArray::<u8>::from_js(&ctx, contents).map_err(|_| {
            Exception::throw_type(
                &ctx,
                "fs.writeFile(path, contents) expects a string or Uint8Array",
            )
        })?;
        bytes
            .as_bytes()
            .ok_or_else(|| {
                Exception::throw_type(
                    &ctx,
                    "fs.writeFile(path, contents) received a detached Uint8Array",
                )
            })?
            .to_vec()
    };
    let grant = grant(&ctx, &path, Access::Write)?;
    let name = grant.describe();
    if contents.len() > MAX_WRITE_BYTES {
        return Err(Exception::throw_range(
            &ctx,
            &format!(
                "`{name}` write is {} bytes, over the {MAX_WRITE_BYTES}-byte fs.writeFile limit",
                contents.len()
            ),
        ));
    }
    let (dir, relative) = grant.into_parts();

    tasks::blocking(&ctx, "fs.writeFile(path, contents)", move || {
        dir.write(&relative, contents)
            .map_err(|error| message("write", &name, &error))
    })
}

#[derive(Clone, Copy)]
enum ReadEncoding {
    Bytes,
    Utf8,
}

impl ReadEncoding {
    fn from_value<'js>(ctx: &Ctx<'js>, value: Option<Value<'js>>) -> JsResult<Self> {
        let Some(value) = value.filter(|value| !value.is_undefined() && !value.is_null()) else {
            return Ok(Self::Bytes);
        };
        let encoding = if value.is_string() {
            String::from_js(ctx, value)?
        } else {
            option::<String>(ctx, "fs.readFile", value, "encoding")?
        };
        match encoding.to_ascii_lowercase().as_str() {
            "utf8" | "utf-8" => Ok(Self::Utf8),
            _ => Err(Exception::throw_type(
                ctx,
                "fs.readFile only supports UTF-8 text decoding",
            )),
        }
    }
}

enum FileContents {
    Bytes(Vec<u8>),
    Text(String),
}

impl<'js> IntoJs<'js> for FileContents {
    fn into_js(self, ctx: &Ctx<'js>) -> JsResult<Value<'js>> {
        match self {
            Self::Bytes(bytes) => TypedArray::<u8>::new(ctx.clone(), bytes)?.into_js(ctx),
            Self::Text(text) => text.into_js(ctx),
        }
    }
}

fn too_large(name: &str, size: u64) -> String {
    format!(
        "`{name}` is {size} bytes, over the {MAX_READ_BYTES}-byte limit for \
         fs.readFile; read it in pieces or keep it out of the script"
    )
}
