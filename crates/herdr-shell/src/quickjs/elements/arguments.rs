use crate::quickjs::components::validation::{ComponentArgumentBudget, component_argument_from_js};
use crate::quickjs::elements::templates;
use crate::quickjs::modules::host as host_modules;
use crate::runtime::entities::EntityHandle;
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

/// One converted argument.
///
/// A JS closure cannot unify the `Ctx<'js>` lifetime with a `Vec<Value<'js>>`
/// parameter, so conversion happens inside `FromJs`, where both lifetimes are
/// still the same one. Handlers become `Persistent` here for the same reason.
pub(in crate::quickjs) enum Argument {
    Value(Bridged),
    Handler(Persistent<Function<'static>>),
    Element(SpecId),
    Entity(EntityHandle),
    RetainedState {
        handle: u64,
        proof: String,
    },
    Array(Vec<Argument>),
    /// A template's sentinel: this position is filled per call rather than now.
    /// Only reachable while a template body is being discovered, because
    /// nothing else hands one out.
    Slot(u16),
}

pub(in crate::quickjs) struct Arguments(pub(in crate::quickjs) SmallVec<[Argument; 2]>);

/// The single argument of a parametric style method.
///
/// Separate from [`Argument`] only because it arrives without an array around
/// it: a style takes one value, and building a JavaScript array to carry it was
/// measurable in the description pass. A function is carried as a marker rather
/// than saved, because no style takes one and the only thing left to do with it
/// is name the method that was handed one.
pub(in crate::quickjs) enum StyleArgument {
    Value(Bridged),
    Handler,
    /// A template's sentinel. See [`Argument::Slot`].
    Slot(u16),
}

impl<'js> FromJs<'js> for StyleArgument {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        if value.as_function().is_some() {
            return Ok(Self::Handler);
        }
        if let Some(slot) = slot_index(&value) {
            return Ok(Self::Slot(slot));
        }
        Ok(Self::Value(bridge(ctx, &value)?))
    }
}

/// The template parameter a value stands for, if it is a sentinel.
///
/// Costs one tag check for the values a description is actually made of — a
/// string, a number, a boolean — because only an object can carry the marker.
/// The property lookup happens for objects, which reach a builder call rarely
/// and reached one as an error before templates existed.
pub(in crate::quickjs) fn slot_index(value: &Value<'_>) -> Option<u16> {
    let object = value.as_object()?;
    let index: Option<f64> = object.get(templates::SENTINEL).ok()?;
    let index = index?;
    (index.is_finite() && index >= 0.0 && index <= f64::from(u16::MAX)).then_some(index as u16)
}

/// Converts one non-function script value.
///
/// The one place the four bridged cases are named, so that [`Arguments`] and
/// [`StyleArgument`] cannot come to disagree about what a script value is.
pub(in crate::quickjs) fn bridge(ctx: &Ctx<'_>, value: &Value<'_>) -> JsResult<Bridged> {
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
    pub(in crate::quickjs) fn values(&self, method: &str) -> JsResult<SmallVec<[Bridged; 2]>> {
        self.0
            .iter()
            .map(|argument| match argument {
                Argument::Value(value) => Ok(value.clone()),
                Argument::Handler(_) => Err(JsError::new_from_js_message(
                    "function",
                    "value",
                    format!("`{method}` does not take a function"),
                )),
                Argument::Slot(_) => Err(JsError::new_from_js_message(
                    "template argument",
                    "value",
                    format!(
                        "`{method}` cannot take a template argument yet; a template fills text \
                         children, style arguments and handlers. Compute the value where the \
                         template is called and pass the result"
                    ),
                )),
                Argument::Element(_)
                | Argument::Entity(_)
                | Argument::RetainedState { .. }
                | Argument::Array(_) => Err(JsError::new_from_js_message(
                    "object",
                    "value",
                    format!("`{method}` does not take an object or array"),
                )),
            })
            .collect()
    }

    /// The first sentinel among these arguments, and which parameter it stands
    /// for.
    pub(in crate::quickjs) fn first_slot(&self) -> Option<(usize, u16)> {
        self.0
            .iter()
            .enumerate()
            .find_map(|(index, argument)| match argument {
                Argument::Slot(slot) => Some((index, *slot)),
                _ => None,
            })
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

        let length = host_modules::bridge_array_len(ctx, &array)?;
        let mut converted = SmallVec::with_capacity(length);
        let mut budget = ComponentArgumentBudget::default();
        for index in 0..length {
            converted.push(component_argument_from_js(
                ctx,
                array.get(index)?,
                0,
                &mut budget,
            )?);
        }

        Ok(Self(converted))
    }
}
