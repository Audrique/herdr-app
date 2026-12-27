use crate::{
    quickjs::execution::values::duration,
    runtime::placement::{ANCHOR_NAMES, SHEET_PLACEMENTS, anchor_from_name, sheet_placement},
    view::root::{DialogOptions, FpsHudRequest, ToastLevel, ToastRequest},
};
use gpui_base::Placement;
use rquickjs::{Ctx, Exception, FromJs, Object, Result as JsResult, Value};
use std::time::Duration;

pub(super) const OPEN_DIALOG: &str = "window.open_dialog(content, options)";
pub(super) const PUSH_TOAST: &str = "window.push_toast(options)";
pub(super) const SHOW_FPS_MONITOR: &str = "show_fps_monitor(options)";

const DIALOG_KEYS: &[&str] = &["escape_dismissable", "backdrop_dismissable"];

impl<'js> FromJs<'js> for DialogOptions {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let Some(object) = options_object(ctx, &value, OPEN_DIALOG)? else {
            return Ok(Self::default());
        };
        reject_unknown_keys(ctx, object, DIALOG_KEYS, OPEN_DIALOG)?;

        let mut options = DialogOptions::default();
        if let Some(dismissable) = object.get::<_, Option<bool>>("escape_dismissable")? {
            options = options.escape_dismissable(dismissable);
        }
        if let Some(dismissable) = object.get::<_, Option<bool>>("backdrop_dismissable")? {
            options = options.backdrop_dismissable(dismissable);
        }

        Ok(options)
    }
}

const FPS_HUD_KEYS: &[&str] = &["anchor", "frame_budget"];

impl<'js> FromJs<'js> for FpsHudRequest {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let Some(object) = options_object(ctx, &value, SHOW_FPS_MONITOR)? else {
            return Ok(Self::default());
        };
        reject_unknown_keys(ctx, object, FPS_HUD_KEYS, SHOW_FPS_MONITOR)?;

        let mut request = FpsHudRequest::default();
        if let Some(anchor) = object.get::<_, Option<String>>("anchor")? {
            request.anchor = anchor_from_name(&anchor).ok_or_else(|| {
                Exception::throw_type(
                    ctx,
                    &format!(
                        "{SHOW_FPS_MONITOR}: unknown anchor `{anchor}`; expected one of {}",
                        ANCHOR_NAMES.join(", ")
                    ),
                )
            })?;
        }
        if let Some(millis) = object.get::<_, Option<f64>>("frame_budget")? {
            let budget = duration(ctx, "show_fps_monitor frame_budget", millis)?;
            if budget.is_zero() {
                return Err(Exception::throw_range(
                    ctx,
                    "frame_budget must be a positive number of milliseconds",
                ));
            }
            request.frame_budget = Some(budget);
        }
        Ok(request)
    }
}

const TOAST_KEYS: &[&str] = &["title", "description", "level", "timeout", "id"];

impl<'js> FromJs<'js> for ToastRequest {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let Some(object) = value.as_object() else {
            return Err(Exception::throw_type(
                ctx,
                &format!("{PUSH_TOAST} expects an object, such as {{ title: \"Saved\" }}"),
            ));
        };
        reject_unknown_keys(ctx, object, TOAST_KEYS, PUSH_TOAST)?;

        let Some(title) = object.get::<_, Option<String>>("title")? else {
            return Err(Exception::throw_type(
                ctx,
                &format!("{PUSH_TOAST} requires a `title`; it is the sentence the user reads"),
            ));
        };

        let mut toast = ToastRequest::new(title);
        if let Some(description) = object.get::<_, Option<String>>("description")? {
            toast = toast.with_description(description);
        }
        if let Some(level) = object.get::<_, Option<String>>("level")? {
            toast = toast.with_level(ToastLevel::from_name(&level).ok_or_else(|| {
                Exception::throw_type(
                    ctx,
                    &format!(
                        "unknown toast level `{level}`, expected {}",
                        listed(&ToastLevel::ALL.map(ToastLevel::as_str))
                    ),
                )
            })?);
        }
        if let Some(id) = object.get::<_, Option<String>>("id")? {
            toast = toast.with_id(id);
        }

        // An absent `timeout` keeps the default; an explicit `null` is the way
        // to ask for a toast that stays until it is dismissed, so the two
        // cannot be collapsed into one `Option`.
        let timeout: Value = object.get("timeout")?;
        if !timeout.is_undefined() {
            toast = toast.with_timeout(parse_timeout(ctx, &timeout)?);
        }

        Ok(toast)
    }
}

fn options_object<'a, 'js>(
    ctx: &Ctx<'js>,
    value: &'a Value<'js>,
    api: &str,
) -> JsResult<Option<&'a Object<'js>>> {
    if value.is_undefined() || value.is_null() {
        return Ok(None);
    }
    match value.as_object() {
        Some(object) => Ok(Some(object)),
        None => Err(Exception::throw_type(
            ctx,
            &format!("{api} expects an options object"),
        )),
    }
}

pub(super) fn parse_placement(ctx: &Ctx<'_>, name: &str) -> JsResult<Placement> {
    sheet_placement(name).ok_or_else(|| {
        Exception::throw_type(
            ctx,
            &format!(
                "unknown sheet placement `{name}`, expected {}",
                listed(SHEET_PLACEMENTS)
            ),
        )
    })
}

fn reject_unknown_keys(
    ctx: &Ctx<'_>,
    object: &Object<'_>,
    known: &[&str],
    api: &str,
) -> JsResult<()> {
    for key in object.keys::<String>() {
        let key = key?;
        if !known.contains(&key.as_str()) {
            return Err(Exception::throw_type(
                ctx,
                &format!(
                    "unknown option `{key}` for {api}; expected {}",
                    listed(known)
                ),
            ));
        }
    }
    Ok(())
}

/// `null` is sticky; a number is milliseconds.
fn parse_timeout(ctx: &Ctx<'_>, value: &Value<'_>) -> JsResult<Option<Duration>> {
    if value.is_null() {
        return Ok(None);
    }

    let ms = value
        .as_number()
        .ok_or_else(|| Exception::throw_type(ctx, "toast timeout must be milliseconds or null"))?;
    duration(ctx, "window.push_toast timeout", ms).map(Some)
}

fn listed(names: &[&str]) -> String {
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => names.concat(),
    }
}
