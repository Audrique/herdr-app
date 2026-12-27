mod modules;
mod standard;
mod styles;
mod surface;
mod views;

pub(super) fn base_declarations() -> String {
    super::type_declarations(&crate::Policy::new())
}
