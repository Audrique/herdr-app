use crate::ComponentDataValue;
use crate::quickjs::modules::host as host_modules;
use rquickjs::{Array, Ctx, Exception, FromJs, Function, Object, Result as JsResult, Value};

const MAX_COMPONENT_DATA_DEPTH: usize = 16;

const MAX_COMPONENT_DATA_NODES: usize = 4096;

const MAX_COMPONENT_DATA_STRING_BYTES: usize = 1024 * 1024;

const MAX_COMPONENT_DATA_OBJECT_KEYS: usize = 1024;

#[derive(Default)]
pub(in crate::quickjs) struct ComponentDataBudget {
    pub(in crate::quickjs) nodes: usize,
    pub(in crate::quickjs) string_bytes: usize,
    pub(in crate::quickjs) keys: usize,
}

pub(in crate::quickjs) fn component_data_from_js<'js>(
    ctx: &Ctx<'js>,
    value: Value<'js>,
    depth: usize,
    budget: &mut ComponentDataBudget,
) -> JsResult<ComponentDataValue> {
    if depth > MAX_COMPONENT_DATA_DEPTH {
        return Err(Exception::throw_range(
            ctx,
            "component delegate data is nested too deeply",
        ));
    }
    budget.nodes = budget.nodes.checked_add(1).ok_or_else(|| {
        Exception::throw_range(ctx, "component delegate data contains too many values")
    })?;
    if budget.nodes > MAX_COMPONENT_DATA_NODES {
        return Err(Exception::throw_range(
            ctx,
            "component delegate data contains too many values",
        ));
    }
    if value.is_null() || value.is_undefined() {
        return Ok(ComponentDataValue::Null);
    }
    if let Some(v) = value.as_bool() {
        return Ok(ComponentDataValue::Boolean(v));
    }
    if let Some(v) = value.as_number() {
        if !v.is_finite() {
            return Err(Exception::throw_type(
                ctx,
                "component delegate numbers must be finite",
            ));
        }
        return Ok(ComponentDataValue::Number(v));
    }
    if let Some(v) = value.as_string() {
        let v = v.to_string()?;
        budget.string_bytes = budget.string_bytes.saturating_add(v.len());
        if budget.string_bytes > MAX_COMPONENT_DATA_STRING_BYTES {
            return Err(Exception::throw_range(
                ctx,
                "component delegate strings exceed the byte limit",
            ));
        }
        return Ok(ComponentDataValue::String(v));
    }
    if value.as_function().is_some() {
        return Err(Exception::throw_type(
            ctx,
            "component delegate data cannot contain functions",
        ));
    }
    if value.is_promise() {
        return Err(Exception::throw_type(
            ctx,
            "component delegate data cannot contain promises",
        ));
    }
    if let Some(array) = value.as_array() {
        let len = host_modules::bridge_array_len(ctx, array)?;
        let mut out = Vec::new();
        out.try_reserve_exact(len)
            .map_err(|_| Exception::throw_range(ctx, "component delegate array is too large"))?;
        for ix in 0..len {
            out.push(component_data_from_js(
                ctx,
                array.get(ix)?,
                depth + 1,
                budget,
            )?);
        }
        return Ok(ComponentDataValue::Array(out));
    }
    if let Some(object) = value.as_object() {
        let object_constructor: Object = ctx.globals().get("Object")?;
        let get_prototype: Function = object_constructor.get("getPrototypeOf")?;
        let prototype: Value = get_prototype.call((object.clone(),))?;
        let ordinary_prototype: Value = object_constructor.get("prototype")?;
        if !prototype.is_null() && prototype != ordinary_prototype {
            return Err(Exception::throw_type(
                ctx,
                "component delegate objects must have Object.prototype or null prototype",
            ));
        }
        let get_symbols: Function = object_constructor.get("getOwnPropertySymbols")?;
        let symbols: Array = get_symbols.call((object.clone(),))?;
        if host_modules::bridge_array_len(ctx, &symbols)? != 0 {
            return Err(Exception::throw_type(
                ctx,
                "component delegate objects cannot contain symbol keys",
            ));
        }
        let get_descriptors: Function = object_constructor.get("getOwnPropertyDescriptors")?;
        let descriptors: Object = get_descriptors.call((object.clone(),))?;
        let mut out = Vec::new();
        for key in object.keys::<String>() {
            budget.keys += 1;
            if budget.keys > MAX_COMPONENT_DATA_OBJECT_KEYS {
                return Err(Exception::throw_range(
                    ctx,
                    "component delegate objects contain too many keys",
                ));
            }
            let key = key?;
            budget.string_bytes = budget.string_bytes.saturating_add(key.len());
            if budget.string_bytes > MAX_COMPONENT_DATA_STRING_BYTES {
                return Err(Exception::throw_range(
                    ctx,
                    "component delegate strings exceed the byte limit",
                ));
            }
            let descriptor: Object = descriptors.get(key.as_str())?;
            let getter: Value = descriptor.get("get")?;
            let setter: Value = descriptor.get("set")?;
            if !getter.is_undefined() || !setter.is_undefined() {
                return Err(Exception::throw_type(
                    ctx,
                    "component delegate objects cannot contain accessors",
                ));
            }
            if matches!(key.as_str(), "__id" | "__handle" | "__componentStateHandle") {
                return Err(Exception::throw_type(
                    ctx,
                    "component delegate data cannot contain shell handles or elements",
                ));
            }
            let value: Value = descriptor.get("value")?;
            out.push((key, component_data_from_js(ctx, value, depth + 1, budget)?));
        }
        return Ok(ComponentDataValue::Object(out));
    }
    Err(Exception::throw_type(
        ctx,
        "component delegate callbacks may return only plain data",
    ))
}

pub(in crate::quickjs) fn component_data_into_js<'js>(
    ctx: &Ctx<'js>,
    value: &ComponentDataValue,
) -> JsResult<Value<'js>> {
    Ok(match value {
        ComponentDataValue::Null => Value::new_null(ctx.clone()),
        ComponentDataValue::Boolean(value) => Value::new_bool(ctx.clone(), *value),
        ComponentDataValue::Number(value) => Value::new_number(ctx.clone(), *value),
        ComponentDataValue::String(value) => {
            rquickjs::String::from_str(ctx.clone(), value)?.into_value()
        }
        ComponentDataValue::Array(values) => {
            let array = Array::new(ctx.clone())?;
            for (index, value) in values.iter().enumerate() {
                array.set(index, component_data_into_js(ctx, value)?)?;
            }
            array.into_value()
        }
        ComponentDataValue::Object(fields) => {
            let object = Object::new(ctx.clone())?;
            object.set_prototype(None)?;
            for (key, value) in fields {
                object.prop(
                    key.as_str(),
                    rquickjs::object::Property::from(component_data_into_js(ctx, value)?)
                        .writable()
                        .enumerable()
                        .configurable(),
                )?;
            }
            object.into_value()
        }
    })
}

pub(in crate::quickjs) struct PlainDataArguments(pub(in crate::quickjs) Vec<ComponentDataValue>);

impl<'js> FromJs<'js> for PlainDataArguments {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        match component_data_from_js(ctx, value, 0, &mut ComponentDataBudget::default())? {
            ComponentDataValue::Array(values) => Ok(Self(values)),
            _ => Err(Exception::throw_type(
                ctx,
                "state operation expects an argument array",
            )),
        }
    }
}

pub(in crate::quickjs) struct DataResult(pub(in crate::quickjs) ComponentDataValue);

impl<'js> rquickjs::IntoJs<'js> for DataResult {
    fn into_js(self, ctx: &Ctx<'js>) -> JsResult<Value<'js>> {
        component_data_into_js(ctx, &self.0)
    }
}

pub(in crate::quickjs) fn state_operation_error(
    ctx: &Ctx<'_>,
    error: anyhow::Error,
) -> rquickjs::Error {
    if let Some(token) = error.downcast_ref::<gpui_base::input::InlineTokenError>()
        && let Ok(exception) = Exception::from_message(ctx.clone(), &token.to_string())
    {
        let _ = exception.as_object().set("code", format!("{token:?}"));
        return exception.throw();
    }
    Exception::throw_type(ctx, &error.to_string())
}
