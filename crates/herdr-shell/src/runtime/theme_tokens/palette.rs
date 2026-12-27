//! Names, script hex strings and native color lookups must cover the same roles.
use crate::runtime::value::Bridged;
use gpui::Hsla;
use gpui_base::ColorTokens;
use serde::{Deserialize, Serialize};

macro_rules! palette {
    ($($name:ident),+ $(,)?) => {
        pub(crate) const COLOR_TOKEN_NAMES: &[&str] = &[$(stringify!($name)),+];

        #[derive(Serialize,Deserialize)]
        pub(super) struct Palette { $( $name: String, )+ }

        impl From<&ColorTokens> for Palette {
            fn from(colors: &ColorTokens) -> Self {
                Self { $($name: hex(colors.$name),)+ }
            }
        }

        impl Palette {
            pub(super) fn apply(self, colors: &mut ColorTokens) -> Result<(), String> {
                $(colors.$name = Bridged::Str(self.$name).as_color()
                    .map_err(|error| format!("theme color `{}`: {error}", stringify!($name)))?;)+
                Ok(())
            }
        }

        pub(super) fn resolve(colors: &ColorTokens, name: &str) -> Option<Hsla> {
            match name {
                $(stringify!($name) => Some(colors.$name),)+
                _ => None,
            }
        }
    };
}

palette! {
    background,
    foreground,
    surface,
    surface_foreground,
    primary,
    primary_foreground,
    secondary,
    secondary_foreground,
    muted,
    muted_foreground,
    accent,
    accent_foreground,
    destructive,
    destructive_foreground,
    border,
    input,
    ring,
    selection,
}

fn hex(color: gpui::Hsla) -> String {
    let c = gpui::Rgba::from(color);
    let b = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c.r), b(c.g), b(c.b))
}

#[test]
fn palette_covers_native_color_roles() {
    let colors = ColorTokens::default();
    let native = serde_json::to_value(colors).unwrap();
    let script = serde_json::to_value(Palette::from(&colors)).unwrap();
    let keys = |object: &serde_json::Value| {
        object
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(keys(&script), keys(&native));
}
