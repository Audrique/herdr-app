//! Conversions at the JS boundary. Host calls accept only data. Dock
//! snapshots and console output follow JSON property omission rules.
use crate::{HostValue, runtime::value::checked_milliseconds};
use rquickjs::{Array, Ctx, Exception, FromJs, IntoJs, Object, Result as JsResult, Value};
use serde_json::Value as Json;
use std::time::{Duration, Instant};

const MAX_HOST_DEPTH: usize = 16;
const MAX_JSON_DEPTH: usize = 64;
const MAX_EXACT_INTEGER: f64 = 9_007_199_254_740_992.0;
pub(in crate::quickjs) const MAX_ARRAY_ITEMS: usize = 10_000;

pub(in crate::quickjs) fn duration(ctx: &Ctx<'_>, api: &str, ms: f64) -> JsResult<Duration> {
    if !ms.is_finite() || ms < 0.0 {
        return Err(Exception::throw_type(
            ctx,
            &format!("{api} expects a non-negative number of milliseconds, got {ms}"),
        ));
    }
    checked_milliseconds(ms)
        .filter(|delay| Instant::now().checked_add(*delay).is_some())
        .ok_or_else(|| {
            Exception::throw_range(
                ctx,
                &format!("{api} milliseconds are outside the supported duration range"),
            )
        })
}

fn checked_length(ctx: &Ctx<'_>, array: &Array<'_>) -> JsResult<usize> {
    // Do not use `Array::len`: rquickjs 0.12 asserts that QuickJS returned a
    // signed integer, while valid JS arrays may have lengths above i32::MAX and
    // QuickJS represents those as floating-point values.
    let length: Value = array.as_object().get("length")?;
    let Some(length) = length.as_number() else {
        return Err(Exception::throw_type(ctx, "array length is not a number"));
    };
    if !length.is_finite() || length < 0.0 || length.fract() != 0.0 {
        return Err(Exception::throw_type(
            ctx,
            "array length must be a finite non-negative integer",
        ));
    }
    if length > u32::MAX as f64 {
        return Err(Exception::throw_range(
            ctx,
            "invalid JavaScript array length",
        ));
    }
    Ok(length as usize)
}

pub(in crate::quickjs) fn array_len(ctx: &Ctx<'_>, array: &Array<'_>) -> JsResult<usize> {
    array_len_named(ctx, array, "array")
}

pub(in crate::quickjs) fn array_len_named(
    ctx: &Ctx<'_>,
    array: &Array<'_>,
    name: &str,
) -> JsResult<usize> {
    let length = checked_length(ctx, array)?;
    if length > MAX_ARRAY_ITEMS {
        return Err(Exception::throw_range(
            ctx,
            &format!("{name} has {length} items, over the {MAX_ARRAY_ITEMS}-item bridge limit"),
        ));
    }
    Ok(length)
}

/// The caller controls the expected size, e.g. a visible range in a native list.
pub(in crate::quickjs) fn require_array_len(
    ctx: &Ctx<'_>,
    array: &Array<'_>,
    expected: usize,
) -> JsResult<()> {
    let count = checked_length(ctx, array)?;
    if count != expected {
        return Err(Exception::throw_range(
            ctx,
            &format!("script returned an array of {count} elements, expected {expected}"),
        ));
    }
    Ok(())
}

/// Count holes too. Native allocation must use the checked length.
pub(in crate::quickjs) fn read_array<'js, T>(
    ctx: &Ctx<'_>,
    array: &Array<'js>,
    mut item: impl FnMut(Value<'js>) -> JsResult<T>,
) -> JsResult<Vec<T>> {
    let len = array_len(ctx, array)?;
    let mut items = Vec::new();
    items.try_reserve_exact(len).map_err(|_| {
        Exception::throw_range(ctx, "array could not be reserved within the bridge limit")
    })?;
    for index in 0..len {
        items.push(item(array.get(index)?)?);
    }
    Ok(items)
}

/// A native function parameter. rquickjs's Vec conversion trusts Array::len.
pub(in crate::quickjs) struct ArrayArg<T>(pub Vec<T>);

impl<'js, T: FromJs<'js>> FromJs<'js> for ArrayArg<T> {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let array = Array::from_js(ctx, value)?;
        read_array(ctx, &array, |item| T::from_js(ctx, item)).map(Self)
    }
}

impl<'js> FromJs<'js> for HostValue {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        host_value(ctx, value, 0)
    }
}

fn host_value<'js>(ctx: &Ctx<'js>, value: Value<'js>, depth: usize) -> JsResult<HostValue> {
    if depth > MAX_HOST_DEPTH {
        return Err(Exception::throw_type(
            ctx,
            &format!("a host argument may not nest more than {MAX_HOST_DEPTH} levels deep"),
        ));
    }

    if value.is_null() || value.is_undefined() {
        return Ok(HostValue::Null);
    }
    if let Some(flag) = value.as_bool() {
        return Ok(HostValue::Bool(flag));
    }
    if let Some(number) = value.as_number() {
        return Ok(HostValue::Number(number));
    }
    if let Some(text) = value.as_string() {
        return Ok(HostValue::Str(text.to_string()?));
    }

    if let Some(array) = value.as_array() {
        return read_array(ctx, array, |value| host_value(ctx, value, depth + 1))
            .map(HostValue::Array);
    }
    if value.as_function().is_some() {
        return Err(Exception::throw_type(
            ctx,
            "a host function cannot be passed a callback; host calls take and return \
             plain data only",
        ));
    }
    if let Some(object) = value.as_object() {
        let mut fields = Vec::new();
        for entry in object.props::<String, Value>() {
            let (key, value) = entry?;
            fields.push((key, host_value(ctx, value, depth + 1)?));
        }
        return Ok(HostValue::Object(fields));
    }

    Err(Exception::throw_type(
        ctx,
        "unsupported host argument; expected null, a boolean, a number, a string, \
         an array or a plain object",
    ))
}

impl<'js> IntoJs<'js> for HostValue {
    fn into_js(self, ctx: &Ctx<'js>) -> JsResult<Value<'js>> {
        Ok(match self {
            HostValue::Null => Value::new_null(ctx.clone()),
            HostValue::Bool(flag) => Value::new_bool(ctx.clone(), flag),
            HostValue::Number(number) => Value::new_number(ctx.clone(), number),
            HostValue::Str(text) => rquickjs::String::from_str(ctx.clone(), &text)?.into_value(),
            HostValue::Array(values) => {
                let array = Array::new(ctx.clone())?;
                for (index, value) in values.into_iter().enumerate() {
                    array.set(index, value)?;
                }
                array.into_value()
            }
            HostValue::Object(fields) => {
                let object = Object::new(ctx.clone())?;
                for (key, value) in fields {
                    object.set(key, value)?;
                }
                object.into_value()
            }
        })
    }
}

/// Borrow a dock payload across the call without serializing and reparsing it.
pub(in crate::quickjs) struct JsonPayload<'a>(pub &'a Json);

impl<'js> IntoJs<'js> for JsonPayload<'_> {
    fn into_js(self, ctx: &Ctx<'js>) -> JsResult<Value<'js>> {
        Ok(match self.0 {
            Json::Null => Value::new_null(ctx.clone()),
            Json::Bool(flag) => Value::new_bool(ctx.clone(), *flag),
            Json::Number(number) => {
                Value::new_number(ctx.clone(), number.as_f64().unwrap_or(f64::NAN))
            }
            Json::String(text) => rquickjs::String::from_str(ctx.clone(), text)?.into_value(),
            Json::Array(items) => {
                let array = Array::new(ctx.clone())?;
                for (index, item) in items.iter().enumerate() {
                    array.set(index, JsonPayload(item))?;
                }
                array.into_value()
            }
            Json::Object(entries) => {
                let object = Object::new(ctx.clone())?;
                for (key, entry) in entries {
                    object.set(key.as_str(), JsonPayload(entry))?;
                }
                object.into_value()
            }
        })
    }
}

pub(in crate::quickjs) fn to_json(ctx: &Ctx<'_>, value: &Value<'_>) -> JsResult<Json> {
    json_value(ctx, value, 0)
}

fn json_value(ctx: &Ctx<'_>, value: &Value<'_>, depth: usize) -> JsResult<Json> {
    if depth > MAX_JSON_DEPTH {
        return Err(Exception::throw_type(
            ctx,
            "value nests more than 64 levels deep; the store holds plain data and \
             cannot hold a reference cycle",
        ));
    }

    if value.is_null() || value.is_undefined() {
        return Ok(Json::Null);
    }
    if let Some(flag) = value.as_bool() {
        return Ok(Json::Bool(flag));
    }
    if let Some(number) = value.as_int() {
        return Ok(Json::Number(number.into()));
    }
    if let Some(number) = value.as_number() {
        // QuickJS can return floats for integer layout fields after a JSON round trip.
        if number.fract() == 0.0 && number.abs() <= MAX_EXACT_INTEGER {
            return Ok(Json::Number((number as i64).into()));
        }
        return serde_json::Number::from_f64(number)
            .map(Json::Number)
            .ok_or_else(|| {
                Exception::throw_type(
                    ctx,
                    "NaN and Infinity have no JSON form and cannot be stored",
                )
            });
    }
    if let Some(text) = value.as_string() {
        return Ok(Json::String(text.to_string()?));
    }
    if let Some(array) = value.as_array() {
        return read_array(ctx, array, |value| json_value(ctx, &value, depth + 1)).map(Json::Array);
    }
    if value.is_function() {
        return Err(Exception::throw_type(
            ctx,
            "a function cannot be stored; the store holds data, not behaviour",
        ));
    }
    if let Some(object) = value.as_object() {
        let mut map = serde_json::Map::new();
        for property in object.props::<String, Value>() {
            let (key, entry) = property?;
            if entry.is_undefined() || entry.is_function() {
                continue;
            }
            map.insert(key, json_value(ctx, &entry, depth + 1)?);
        }
        return Ok(Json::Object(map));
    }

    Err(Exception::throw_type(
        ctx,
        "unsupported value; the store holds null, booleans, numbers, strings, \
         arrays and plain objects",
    ))
}

#[test]
fn a_sparse_huge_host_array_is_a_catchable_error() {
    let runtime = crate::ShellRuntime::new().unwrap();
    let error = runtime
        .with_js(|ctx| {
            ctx.eval::<HostValue, _>("const values=[]; values.length=0xffffffff; values")
        })
        .unwrap_err();
    let message = error.to_string();
    assert!(
        message.contains("array") && message.contains("limit"),
        "{message}"
    );
}
