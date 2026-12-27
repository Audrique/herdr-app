//! Validate motion at the script boundary. Native replay and the description
//! use the same policy, including the precision of the native spring solver.
use super::{Params, methods::MotionMethod};
use crate::runtime::value::{Bridged, checked_milliseconds};
use std::{rc::Rc, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MotionProperty {
    Opacity,
    Width,
    Height,
    Left,
    Top,
}

impl MotionProperty {
    pub(crate) fn channel(self) -> &'static str {
        match self {
            Self::Opacity => "opacity",
            Self::Width => "width",
            Self::Height => "height",
            Self::Left => "left",
            Self::Top => "top",
        }
    }

    fn parse(name: &str) -> Result<Self, &'static str> {
        [
            Self::Opacity,
            Self::Width,
            Self::Height,
            Self::Left,
            Self::Top,
        ]
        .into_iter()
        .find(|value| value.channel() == name)
        .ok_or("supports opacity, width, height, left or top")
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Curve {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
}

impl Curve {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::EaseIn => "ease-in",
            Self::EaseOut => "ease-out",
            Self::EaseInOut => "ease-in-out",
        }
    }

    fn parse(name: &str) -> Result<Self, &'static str> {
        [Self::Linear, Self::EaseIn, Self::EaseOut, Self::EaseInOut]
            .into_iter()
            .find(|value| value.name() == name)
            .ok_or("easing must be linear, ease-in, ease-out or ease-in-out")
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Motion {
    Transition {
        property: MotionProperty,
        duration: Duration,
        delay: Duration,
        easing: Curve,
    },
    Spring {
        property: MotionProperty,
        response: Duration,
        damping: f32,
        epsilon: f32,
    },
}

impl Motion {
    pub(crate) fn property(&self) -> MotionProperty {
        match self {
            Self::Transition { property, .. } | Self::Spring { property, .. } => *property,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Loop {
    pub property: MotionProperty,
    pub from: f32,
    pub to: f32,
    pub period: f64,
    pub easing: Curve,
}

#[derive(Clone, Debug)]
pub(crate) enum Animation {
    Track(Motion),
    Loop(Loop),
    Frames(f64, Rc<[String]>),
    Spin(Duration),
}

fn duration(ms: f64) -> Result<Duration, &'static str> {
    checked_milliseconds(ms)
        .filter(|_| ms >= 0.0)
        .ok_or("expected a finite non-negative interval")
}

impl Animation {
    pub(crate) fn parse(method: MotionMethod, args: Params) -> Result<Self, &'static str> {
        use Bridged::{Number, Str};
        use MotionMethod::{Frames, Spin, Spring, Transition};
        match (method, args.as_slice()) {
            (Transition, [Str(name), Number(ms), Number(delay), Str(easing)]) => {
                Ok(Self::Track(Motion::Transition {
                    property: MotionProperty::parse(name)?,
                    duration: duration(*ms)?,
                    delay: duration(*delay)?,
                    easing: Curve::parse(easing)?,
                }))
            }
            (Spring, [Str(name), Number(response), damping, epsilon]) => {
                Ok(Self::Track(Motion::Spring {
                    property: MotionProperty::parse(name)?,
                    response: duration(*response)?,
                    damping: damping
                        .finite_number()
                        .filter(|v| *v >= 0.0)
                        .ok_or("damping must be a finite non-negative number in native range")?,
                    epsilon: epsilon
                        .finite_number()
                        .filter(|v| *v > 0.0)
                        .ok_or("epsilon must be a finite positive number in native range")?,
                }))
            }
            (MotionMethod::Loop, [Str(name), from, to, Number(period), Str(easing)])
                if period.is_finite() =>
            {
                Ok(Self::Loop(Loop {
                    property: MotionProperty::parse(name)?,
                    from: from
                        .finite_number()
                        .ok_or("from must be a finite native number")?,
                    to: to
                        .finite_number()
                        .ok_or("to must be a finite native number")?,
                    period: period.max(100.0),
                    easing: Curve::parse(easing)?,
                }))
            }
            (Spin, [Number(period)]) if period.is_finite() => {
                Ok(Self::Spin(duration(period.max(100.0))?))
            }
            (Frames, [Number(step), _, ..]) if step.is_finite() => {
                let step = step.max(16.0);
                let labels = args
                    .into_iter()
                    .skip(1)
                    .map(|arg| match arg {
                        Str(label) => Ok(label),
                        _ => Err("expected a non-empty array of strings"),
                    })
                    .collect::<Result<_, _>>()?;
                Ok(Self::Frames(step, labels))
            }
            _ => Err("invalid animation arguments"),
        }
    }
}
