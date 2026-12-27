use crate::quickjs::execution::values;
use crate::runtime::value::Bridged;
use rquickjs::{
    Ctx, Error as JsError, Exception, FromJs, Function, Persistent, Result as JsResult, Value,
};
use smallvec::SmallVec;

pub(in crate::quickjs) fn finite_number(value: &Bridged) -> Option<f32> {
    value.as_f32().ok().filter(|number| number.is_finite())
}

pub(in crate::quickjs) fn finite_whole_number(value: &Bridged) -> Option<f32> {
    finite_number(value).filter(|number| number.fract() == 0.0)
}

/// One converted argument.
///
/// A JS closure cannot unify the `Ctx<'js>` lifetime with a `Vec<Value<'js>>`
/// parameter, so conversion happens inside `FromJs`, where both lifetimes are
/// still the same one. Handlers become `Persistent` here for the same reason.
pub(in crate::quickjs) enum Argument {
    Value(Bridged),
    Handler(Persistent<Function<'static>>),
}

pub(in crate::quickjs) struct Arguments(SmallVec<[Argument; 2]>);

impl<'js> FromJs<'js> for Argument {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        if let Some(handler) = value.as_function() {
            return Ok(Self::Handler(Persistent::save(ctx, handler.clone())));
        }
        Ok(Self::Value(bridge(ctx, &value)?))
    }
}

fn bridge(ctx: &Ctx<'_>, value: &Value<'_>) -> JsResult<Bridged> {
    Ok(if value.is_null() || value.is_undefined() {
        Bridged::Nil
    } else if let Some(flag) = value.as_bool() {
        Bridged::Bool(flag)
    } else if let Some(number) = value.as_number() {
        Bridged::Number(number)
    } else if let Some(text) = value.as_string() {
        Bridged::Str(text.to_string()?)
    } else {
        return Err(Exception::throw_type(
            ctx,
            "unsupported argument type; expected null, boolean, number, string or function",
        ));
    })
}

impl Arguments {
    pub(in crate::quickjs) fn values(self, method: &str) -> JsResult<SmallVec<[Bridged; 2]>> {
        self.0
            .into_iter()
            .map(|argument| match argument {
                Argument::Value(value) => Ok(value),
                Argument::Handler(_) => Err(JsError::new_from_js_message(
                    "function",
                    "value",
                    format!("`{method}` does not take a function"),
                )),
            })
            .collect()
    }

    pub(in crate::quickjs) fn first_value(&self) -> Option<&Bridged> {
        match self.0.first() {
            Some(Argument::Value(value)) => Some(value),
            _ => None,
        }
    }

    pub(in crate::quickjs) fn first_handler(&self) -> Option<Persistent<Function<'static>>> {
        self.handler_at(0)
    }

    /// The handler at one position, for the two methods that take an argument
    /// before it.
    pub(in crate::quickjs) fn handler_at(
        &self,
        index: usize,
    ) -> Option<Persistent<Function<'static>>> {
        match self.0.get(index) {
            Some(Argument::Handler(handler)) => Some(handler.clone()),
            _ => None,
        }
    }
}

impl<'js> FromJs<'js> for Arguments {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let array = value
            .into_array()
            .ok_or_else(|| Exception::throw_type(ctx, "expected an argument list"))?;

        let length = values::array_len(ctx, &array)?;
        let mut converted = SmallVec::with_capacity(length);
        for index in 0..length {
            converted.push(array.get(index)?);
        }
        Ok(Self(converted))
    }
}
