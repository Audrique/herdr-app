use crate::quickjs::execution::values;
use crate::runtime::value::Bridged;
use crate::view::spec::SpecId;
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

pub(super) struct ElementId(pub SpecId);

impl ElementId {
    pub(super) fn parse(ctx: &Ctx<'_>, number: Option<f64>) -> JsResult<Self> {
        number
            .filter(|n| f64::from(*n as SpecId) == *n)
            .map(|n| Self(n as SpecId))
            .ok_or_else(|| {
                Exception::throw_type(ctx, "expected an element with a whole, non-negative ID")
            })
    }
}

impl<'js> FromJs<'js> for ElementId {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        Self::parse(ctx, value.as_number())
    }
}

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
    pub(super) fn element(&self, ctx: &Ctx<'_>) -> JsResult<SpecId> {
        let number = match self.first_value() {
            Some(Bridged::Number(number)) => Some(*number),
            _ => None,
        };
        Ok(ElementId::parse(ctx, number)?.0)
    }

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
