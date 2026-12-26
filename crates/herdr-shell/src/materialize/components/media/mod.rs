mod path;
use crate::materialize::{MaterializeParts, element_id, warn_unhonoured_a11y};
use crate::view::spec::{BackgroundSpec, SpecId, SpecNode};
use gpui::{AnyElement, InteractiveElement as _, IntoElement, Refineable as _, Styled};

pub(super) fn svg(path: String, inherited: gpui::Hsla, parts: Box<MaterializeParts>) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        svg_animation,
        ..
    } = *parts;
    warn_unhonoured_a11y(&behavior, "svg", &[]);
    let path = crate::AppAssets::cache_key(&path);
    let mut image = gpui::svg().path(path);
    image.style().refine(&refinement);
    // GPUI reads the SVG's own text color before inherited styles are available.
    image.style().text.color = Some(inherited);
    if let Some(animation) = svg_animation {
        image = image.with_timed_transformation(animation);
    }
    image.into_any_element()
}

pub(super) fn image(path: String, id: SpecId, parts: Box<MaterializeParts>) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        ..
    } = *parts;
    warn_unhonoured_a11y(&behavior, "image", &[]);
    let mut source = gpui::ImageSource::from(path);
    if let gpui::ImageSource::Resource(gpui::Resource::Embedded(path)) = &mut source {
        *path = crate::AppAssets::cache_key(path);
    }
    // A stable identity preserves the current frame of an animated image.
    let mut image = gpui::img(source).id(element_id(id, behavior.key));
    image.style().refine(&refinement);
    image.into_any_element()
}

pub(super) fn path(
    node: &SpecNode,
    fill: bool,
    background: BackgroundSpec,
    stroke_width: f32,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        ..
    } = *parts;
    warn_unhonoured_a11y(&behavior, "path", &[]);
    path::NativePath::new(
        fill,
        background,
        stroke_width,
        node.ops().to_vec(),
        refinement,
    )
    .into_any_element()
}
