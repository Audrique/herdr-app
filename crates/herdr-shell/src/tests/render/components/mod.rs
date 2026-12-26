mod button;
mod effects;
mod exports;
mod materialize;
mod modules;
mod schema;
mod slots;
mod state;

use gpui::IntoElement as _;

struct BlankComponent;
impl crate::ComponentMaterializer for BlankComponent {
    fn materialize(&self, _: crate::MaterializeRequest<'_>) -> anyhow::Result<gpui::AnyElement> {
        Ok(gpui::div().into_any_element())
    }
}
