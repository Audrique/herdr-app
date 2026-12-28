//! Desktop methods exposed through the script context and window prelude.
mod storage;
#[cfg(test)]
mod tests;

use crate::{host::capability::is_openable_url, runtime::scope};
use gpui::{App, ClipboardItem};
use rquickjs::{Ctx, Exception, Result as JsResult, function::Func};

pub(super) fn install(ctx: &Ctx<'_>) -> JsResult<()> {
    let globals = ctx.globals();
    globals.set("__clipboard_read_text", Func::from(read_from_clipboard))?;
    globals.set("__clipboard_write_text", Func::from(write_to_clipboard))?;
    globals.set("__open_url", Func::from(open_url))?;

    storage::install(ctx)
}

// Use the same URL gate as a declarative Link.
fn open_url(ctx: Ctx<'_>, url: String) -> JsResult<()> {
    if !is_openable_url(&url) {
        return Err(Exception::throw_type(
            &ctx,
            "cx.open_url(url) expects an absolute HTTP(S) URL with a host",
        ));
    }
    with_app(&ctx, "cx.open_url(url)", move |app| {
        scope::policy().open_url(&url, app)
    })
}

fn read_from_clipboard(ctx: Ctx<'_>) -> JsResult<Option<String>> {
    if !scope::policy().capabilities().is_clipboard_readable() {
        return Err(Exception::throw_type(&ctx, CLIPBOARD_READ_DENIED));
    }
    with_app(&ctx, "cx.read_from_clipboard()", |app| {
        app.read_from_clipboard().and_then(|item| item.text())
    })
}

fn write_to_clipboard(ctx: Ctx<'_>, text: String) -> JsResult<()> {
    if !scope::policy().capabilities().is_clipboard_writable() {
        return Err(Exception::throw_type(&ctx, CLIPBOARD_WRITE_DENIED));
    }
    with_app(&ctx, "cx.write_to_clipboard(text)", move |app| {
        app.write_to_clipboard(ClipboardItem::new_string(text))
    })
}

const CLIPBOARD_READ_DENIED: &str =
    "reading the clipboard is not granted; declare capabilities.clipboard.read in the manifest";
const CLIPBOARD_WRITE_DENIED: &str =
    "writing the clipboard is not granted; declare capabilities.clipboard.write in the manifest";

fn with_app<R>(ctx: &Ctx<'_>, what: &str, body: impl FnOnce(&mut App) -> R) -> JsResult<R> {
    scope::with_current_app(body).ok_or_else(|| {
        Exception::throw_type(
            ctx,
            &format!(
                "{what} needs a live host call; call it from render, an event handler or a task"
            ),
        )
    })
}
