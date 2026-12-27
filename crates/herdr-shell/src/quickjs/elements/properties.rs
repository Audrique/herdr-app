//! Reject malformed properties at the script call site, before a frame can consume them.
use crate::{
    components::a11y, host::capability::is_openable_url, runtime::value::Bridged,
    view::spec::methods::Property,
};
use rquickjs::{Ctx, Exception, Result as JsResult};

fn finite_number(value: &Bridged) -> Option<f32> {
    value.as_f32().ok().filter(|n| n.is_finite())
}

pub(super) fn validate(ctx: &Ctx<'_>, name: Property, args: &[Bridged]) -> JsResult<()> {
    let first = args.first();
    let text = || match first {
        Some(Bridged::Str(s)) => Some(s.as_str()),
        _ => None,
    };
    let invalid = |message: &str| Exception::throw_type(ctx, message);
    match name {
        Property::Id if text().is_none() => {
            return Err(invalid(
                "id(name) expects a string; it is the element's stable identity, so it must not change between renders",
            ));
        }
        Property::Tooltip if text().is_none() => {
            return Err(invalid(
                "tooltip(text) expects a string; a tooltip built from an element is not bound yet",
            ));
        }
        Property::Value if first.and_then(finite_number).is_none() => {
            return Err(invalid("value(percent) expects a number between 0 and 100"));
        }
        Property::SetPosition => {
            let position = first.and_then(Bridged::count);
            let size = args.get(1).and_then(Bridged::count);
            if !matches!((position,size),(Some(p),Some(n)) if (1..=n).contains(&p)) {
                return Err(invalid(
                    "set_position(position, size) expects whole finite numbers with 1 <= position <= size",
                ));
            }
        }
        Property::SizeRange => {
            let min = first.and_then(finite_number).ok_or_else(|| {
                Exception::throw_range(
                    ctx,
                    "size_range minimum does not fit the native pixel range",
                )
            })?;
            if let Some(max) = args.get(1) {
                let max = finite_number(max).ok_or_else(|| {
                    Exception::throw_range(
                        ctx,
                        "size_range maximum does not fit the native pixel range",
                    )
                })?;
                if max < min {
                    return Err(Exception::throw_range(
                        ctx,
                        "size_range maximum must be greater than or equal to its minimum",
                    ));
                }
            }
        }
        Property::RowCount | Property::ColumnCount if first.and_then(Bridged::count).is_none() => {
            return Err(invalid(&format!(
                "{name}(count) expects a non-negative whole finite number"
            )));
        }
        Property::Role => {
            let named = text().ok_or_else(|| {
                invalid("role(name) expects a string; see the Role type in gpui-kit.d.ts")
            })?;
            if named == a11y::FILTERED_ROLE {
                return Err(Exception::throw_type(
                    ctx,
                    "role(\"generic_container\") announces nothing: GPUI filters that \
                             role out of the accessibility tree. Leave the role off instead, \
                             or name the role the element really has",
                ));
            }
            if a11y::role_from_name(named).is_none() {
                return Err(Exception::throw_type(
                    ctx,
                    &format!(
                        "unknown accessibility role `{named}`; the names mirror \
                                 gpui::Role in snake_case — see the Role type in gpui-kit.d.ts"
                    ),
                ));
            }
        }
        Property::TabIndex if first.and_then(Bridged::tab_index).is_none() => {
            return Err(invalid("tab_index(index) expects a whole number"));
        }
        Property::Href => {
            let target = text().ok_or_else(|| invalid("href(url) expects a string"))?;
            if !is_openable_url(target) {
                return Err(invalid(
                    "href(url) expects an absolute HTTP(S) URL with a host",
                ));
            }
        }
        _ => {}
    }
    Ok(())
}
