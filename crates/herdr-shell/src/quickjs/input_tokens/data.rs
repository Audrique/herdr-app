use crate::components::input_tokens::Data;
use crate::quickjs::modules::host as host_modules;
use rquickjs::{Array, Ctx, Exception, FromJs, Function, Object, Result as JsResult, Value};
const MAX_DEPTH: usize = 16;
const MAX_NODES: usize = 4096;
const MAX_STRING_BYTES: usize = 1024 * 1024;
const MAX_OBJECT_KEYS: usize = 1024;

#[derive(Default)]
struct Budget {
    nodes: usize,
    string_bytes: usize,
    keys: usize,
}

fn read_value<'js>(
    ctx: &Ctx<'js>,
    value: Value<'js>,
    depth: usize,
    budget: &mut Budget,
) -> JsResult<Data> {
    if depth > MAX_DEPTH {
        return Err(Exception::throw_range(
            ctx,
            "text operation data is nested too deeply",
        ));
    }
    budget.nodes = budget.nodes.checked_add(1).ok_or_else(|| {
        Exception::throw_range(ctx, "text operation data contains too many values")
    })?;
    if budget.nodes > MAX_NODES {
        return Err(Exception::throw_range(
            ctx,
            "text operation data contains too many values",
        ));
    }
    if value.is_null() || value.is_undefined() {
        return Ok(Data::Null);
    }
    if let Some(v) = value.as_bool() {
        return Ok(Data::Boolean(v));
    }
    if let Some(v) = value.as_number() {
        if !v.is_finite() {
            return Err(Exception::throw_type(
                ctx,
                "text operation numbers must be finite",
            ));
        }
        return Ok(Data::Number(v));
    }
    if let Some(v) = value.as_string() {
        let v = v.to_string()?;
        budget.string_bytes = budget.string_bytes.saturating_add(v.len());
        if budget.string_bytes > MAX_STRING_BYTES {
            return Err(Exception::throw_range(
                ctx,
                "text operation strings exceed the byte limit",
            ));
        }
        return Ok(Data::String(v));
    }
    if value.as_function().is_some() {
        return Err(Exception::throw_type(
            ctx,
            "text operation data cannot contain functions",
        ));
    }
    if value.is_promise() {
        return Err(Exception::throw_type(
            ctx,
            "text operation data cannot contain promises",
        ));
    }
    if let Some(array) = value.as_array() {
        let len = host_modules::bridge_array_len(ctx, array)?;
        let mut out = Vec::new();
        out.try_reserve_exact(len)
            .map_err(|_| Exception::throw_range(ctx, "text operation array is too large"))?;
        for ix in 0..len {
            out.push(read_value(ctx, array.get(ix)?, depth + 1, budget)?);
        }
        return Ok(Data::Array(out));
    }
    if let Some(object) = value.as_object() {
        let object_constructor: Object = ctx.globals().get("Object")?;
        let get_prototype: Function = object_constructor.get("getPrototypeOf")?;
        let prototype: Value = get_prototype.call((object.clone(),))?;
        let ordinary_prototype: Value = object_constructor.get("prototype")?;
        if !prototype.is_null() && prototype != ordinary_prototype {
            return Err(Exception::throw_type(
                ctx,
                "text operation objects must have Object.prototype or null prototype",
            ));
        }
        let get_symbols: Function = object_constructor.get("getOwnPropertySymbols")?;
        let symbols: Array = get_symbols.call((object.clone(),))?;
        if host_modules::bridge_array_len(ctx, &symbols)? != 0 {
            return Err(Exception::throw_type(
                ctx,
                "text operation objects cannot contain symbol keys",
            ));
        }
        let get_descriptors: Function = object_constructor.get("getOwnPropertyDescriptors")?;
        let descriptors: Object = get_descriptors.call((object.clone(),))?;
        let mut out = Vec::new();
        for key in object.keys::<String>() {
            budget.keys += 1;
            if budget.keys > MAX_OBJECT_KEYS {
                return Err(Exception::throw_range(
                    ctx,
                    "text operation objects contain too many keys",
                ));
            }
            let key = key?;
            budget.string_bytes = budget.string_bytes.saturating_add(key.len());
            if budget.string_bytes > MAX_STRING_BYTES {
                return Err(Exception::throw_range(
                    ctx,
                    "text operation strings exceed the byte limit",
                ));
            }
            let descriptor: Object = descriptors.get(key.as_str())?;
            let getter: Value = descriptor.get("get")?;
            let setter: Value = descriptor.get("set")?;
            if !getter.is_undefined() || !setter.is_undefined() {
                return Err(Exception::throw_type(
                    ctx,
                    "text operation objects cannot contain accessors",
                ));
            }
            if matches!(key.as_str(), "__id" | "__handle") {
                return Err(Exception::throw_type(
                    ctx,
                    "text operation data cannot contain shell handles or elements",
                ));
            }
            let value: Value = descriptor.get("value")?;
            out.push((key, read_value(ctx, value, depth + 1, budget)?));
        }
        return Ok(Data::Object(out));
    }
    Err(Exception::throw_type(
        ctx,
        "text operations accept only plain data",
    ))
}

fn write_value<'js>(ctx: &Ctx<'js>, value: &Data) -> JsResult<Value<'js>> {
    Ok(match value {
        Data::Null => Value::new_null(ctx.clone()),
        Data::Boolean(value) => Value::new_bool(ctx.clone(), *value),
        Data::Number(value) => Value::new_number(ctx.clone(), *value),
        Data::String(value) => rquickjs::String::from_str(ctx.clone(), value)?.into_value(),
        Data::Array(values) => {
            let array = Array::new(ctx.clone())?;
            for (index, value) in values.iter().enumerate() {
                array.set(index, write_value(ctx, value)?)?;
            }
            array.into_value()
        }
        Data::Object(fields) => {
            let object = Object::new(ctx.clone())?;
            object.set_prototype(None)?;
            for (key, value) in fields {
                object.prop(
                    key.as_str(),
                    rquickjs::object::Property::from(write_value(ctx, value)?)
                        .writable()
                        .enumerable()
                        .configurable(),
                )?;
            }
            object.into_value()
        }
    })
}

pub(in crate::quickjs) struct TextArguments(pub(in crate::quickjs) Vec<Data>);

impl<'js> FromJs<'js> for TextArguments {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        match read_value(ctx, value, 0, &mut Budget::default())? {
            Data::Array(values) => Ok(Self(values)),
            _ => Err(Exception::throw_type(
                ctx,
                "text operation expects an argument array",
            )),
        }
    }
}

impl<'js> rquickjs::IntoJs<'js> for Data {
    fn into_js(self, ctx: &Ctx<'js>) -> JsResult<Value<'js>> {
        write_value(ctx, &self)
    }
}

pub(in crate::quickjs) fn operation_error(ctx: &Ctx<'_>, error: anyhow::Error) -> rquickjs::Error {
    if let Some(token) = error.downcast_ref::<gpui_base::input::InlineTokenError>()
        && let Ok(exception) = Exception::from_message(ctx.clone(), &token.to_string())
    {
        let _ = exception.as_object().set("code", format!("{token:?}"));
        return exception.throw();
    }
    Exception::throw_type(ctx, &error.to_string())
}
