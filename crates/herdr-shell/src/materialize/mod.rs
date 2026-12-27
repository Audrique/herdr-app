//! Replay snapshots into GPUI elements. Lazy rows and dock chrome use a
//! temporary arena and charge script work to the current frame budget.
//! Their factories cannot retain state, register callbacks or request a render.

mod build;
mod components;
mod interaction;
mod motion;
mod operations;
mod slots;
pub(crate) mod style;
#[cfg(test)]
mod tests;

use build::checking;
use components::materialize_component;
pub(crate) use interaction::a11y;
pub(crate) use operations::placement::{ANCHOR_NAMES, anchor_from_name, dock_placement};
pub(crate) use style::theme_tokens;

use crate::components::registry::{Children, SlotSpecs, Slots};
use crate::materialize::interaction::dispatch::{
    dispatch_change, dispatch_click, dispatch_resize, dispatch_signal,
};
use crate::materialize::interaction::focus::{
    content_focus, tracked_focus, warn_unhonoured_a11y, with_aria, with_gpui_focus,
};
use crate::materialize::interaction::with_input_handlers;
use crate::materialize::motion::timeline::{Loop, apply_loops, svg_animation};
use crate::materialize::motion::{apply_motion, motion_element_id};
use crate::materialize::operations::{resolve_ops, warn_unsupported, warn_without_surface};
use crate::materialize::slots::{resolve_slot, take_slot, take_slot_spec, warn_unread_slots};
use crate::quickjs::ShellRuntime;
use crate::view::snapshot::RenderSnapshot;
use crate::view::spec::{CallbackId, Component, SpecArena, SpecId, SpecNode};
use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    Refineable as _, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window,
    div,
};
use smallvec::SmallVec;
use std::rc::Rc;
use std::time::Duration;

fn materialize_factory_subtree(
    runtime: &Rc<ShellRuntime>,
    snapshot: &RenderSnapshot,
    root: SpecId,
    inherited: gpui::Hsla,
    window: &mut Window,
    cx: &mut App,
) -> anyhow::Result<AnyElement> {
    build::subtree(|| {
        materialize_node(
            runtime,
            Some(snapshot),
            snapshot.arena(),
            root,
            inherited,
            window,
            cx,
        )
    })
}

/// The description and inherited color used to render a node and its typed slots.
/// A resizable panel must keep its size constraints until its group constructs it.
#[derive(Clone, Copy)]
struct RenderNode<'a> {
    runtime: &'a Rc<ShellRuntime>,
    snapshot: Option<&'a RenderSnapshot>,
    arena: &'a SpecArena,
    id: SpecId,
    node: &'a SpecNode,
    inherited: gpui::Hsla,
}

impl<'a> RenderNode<'a> {
    fn ids(&self) -> &'a [SpecId] {
        self.node.children()
    }

    fn children(&self, node: &SpecNode, window: &mut Window, cx: &mut App) -> Children {
        node.children()
            .iter()
            .map(|child| self.element(*child, window, cx))
            .collect()
    }

    fn component(&self, id: SpecId) -> Option<&'a Component> {
        self.arena.node(id).and_then(SpecNode::component)
    }

    /// The ordinary path, for every child the parent does not own.
    fn element(&self, id: SpecId, window: &mut Window, cx: &mut App) -> AnyElement {
        materialize_node(
            self.runtime,
            self.snapshot,
            self.arena,
            id,
            self.inherited,
            window,
            cx,
        )
    }

    /// Resolve styling and children for a typed child built by its parent.
    fn parts(&self, id: SpecId, window: &mut Window, cx: &mut App) -> Option<NodeParts> {
        let node = self.arena.node(id)?;
        let component = node.component()?;
        let (mut refinement, behavior, states, motions, slots) = resolve_ops(self.arena, node);
        apply_motion(
            motion_element_id(id, behavior.key.clone(), component),
            &motions,
            &mut refinement,
            window,
            cx,
        );
        for (name, _) in slots.iter() {
            tracing::warn!(
                "{} has no `{name}` slot, so the element given to it is not rendered at all",
                component.name()
            );
        }
        let inherited = refinement.text.color.unwrap_or(self.inherited);
        let children = Self { inherited, ..*self }.children(node, window, cx);
        Some(NodeParts {
            refinement,
            behavior,
            states,
            children,
        })
    }
}

/// One child resolved but not yet constructed. See [`RenderNode::parts`].
struct NodeParts {
    refinement: StyleRefinement,
    behavior: Behavior,
    states: StateStyles,
    children: Children,
}

/// Whether this component reads its children as descriptions. See
/// [`RenderNode`].
fn takes_typed_children(component: &Component) -> bool {
    matches!(component, Component::Resizable(..))
}

/// Style refinements that apply only in a runtime state.
#[derive(Default)]
struct StateStyles {
    hover: Option<StyleRefinement>,
    active: Option<StyleRefinement>,
    focus: Option<StyleRefinement>,
}

impl StateStyles {
    fn is_empty(&self) -> bool {
        self.hover.is_none() && !self.needs_identity()
    }

    /// `active` and `focus` need a stable element identity; `hover` does not.
    fn needs_identity(&self) -> bool {
        self.active.is_some() || self.focus.is_some()
    }
}

#[derive(Default)]
struct Behavior {
    frames: Option<(f64, Vec<String>)>,
    loops: SmallVec<[Loop; 1]>,
    spin: Option<f64>,
    disabled: bool,
    selectable: Option<bool>,
    text_scrollable: Option<bool>,
    raw_html: Option<bool>,
    on_link_click: Option<CallbackId>,
    on_selection_change: Option<CallbackId>,
    /// Ranges use UTF-16 offsets into the original Markdown.
    text_highlights: Vec<(usize, usize, gpui::Hsla)>,

    controls_right: bool,
    selected: bool,
    checked: bool,
    /// A toggle announces pressed, while a checkbox announces checked.
    pressed: bool,
    /// Without an explicit ID, inserting a sibling changes the positional identity.
    key: Option<SharedString>,
    accessibility_label: Option<SharedString>,
    href: Option<SharedString>,
    on_click: Option<CallbackId>,
    on_change: Option<CallbackId>,
    token: Option<CallbackId>,
    on_token_click: Option<CallbackId>,
    on_token_hover: Option<CallbackId>,
    on_mouse_move: Option<CallbackId>,
    on_window_mouse_move: Option<CallbackId>,
    on_hover: Option<CallbackId>,
    on_key_down: Option<CallbackId>,
    on_key_up: Option<CallbackId>,
    on_modifiers_changed: Option<CallbackId>,
    on_mouse_down: SmallVec<[(MouseButton, CallbackId); 1]>,
    on_mouse_up: SmallVec<[(MouseButton, CallbackId); 1]>,
    on_window_mouse_up: SmallVec<[(MouseButton, CallbackId); 1]>,
    /// Capture runs before the target handles the press.
    on_mouse_down_out: Option<CallbackId>,
    on_drop: Option<CallbackId>,
    drag_paths: Option<crate::DraggedPaths>,
    on_scroll_wheel: Option<CallbackId>,
    on_pinch: Option<CallbackId>,
    on_action: SmallVec<[(SharedString, CallbackId); 1]>,
    aria_level: Option<usize>,
    keep_mounted: bool,
    key_context: Option<SharedString>,

    on_step: Option<CallbackId>,
    on_open_change: Option<CallbackId>,
    on_confirm: Option<CallbackId>,
    on_dismiss: Option<CallbackId>,
    scroll_x: bool,
    scroll_y: bool,
    scrollbar: bool,
    scrollbar_mode: Option<gpui_base::ScrollbarMode>,
    scroll_size: Option<gpui::Size<Pixels>>,
    viewport_from_layout: bool,
    panel_size: Option<Pixels>,
    size_range: Option<std::ops::Range<Pixels>>,
    visible: Option<bool>,
    on_resize: Option<CallbackId>,
    on_size_change: Option<CallbackId>,
    on_item_click: Option<CallbackId>,
    on_item_secondary_click: Option<CallbackId>,
    item_to_measure_index: Option<usize>,
    dock_commands: SmallVec<[crate::view::dock::DockAction; 2]>,
    dock_chrome: crate::view::dock::DockChromeHooks,
    virtual_scroll: Option<crate::runtime::entities::EntityHandle>,
    position_in_set: Option<(usize, usize)>,
    value: Option<f32>,
    indeterminate: bool,
    axis: Option<gpui::Axis>,
    row_count: Option<usize>,
    column_count: Option<usize>,
    start: bool,
    range_style: Option<StyleRefinement>,
    cell_style: Option<StyleRefinement>,
    cell_active_style: Option<StyleRefinement>,
    caret_style: Option<StyleRefinement>,
    /// None delegates control to the native component.
    open: Option<bool>,
    default_open: bool,
    overlay_closable: Option<bool>,
    anchor: Option<gpui::Anchor>,
    frame_budget: Option<Duration>,
    mouse_button: Option<MouseButton>,
    tooltip: Option<SharedString>,
    open_delay: Option<Duration>,
    close_delay: Option<Duration>,
    /// An explicit focus handle owns tab order across renders.
    focus_handle: Option<crate::runtime::entities::EntityHandle>,
    content_focus_handle: Option<crate::runtime::entities::EntityHandle>,
    tab_index: Option<isize>,
    tab_stop: Option<bool>,
    role: Option<gpui::Role>,
    aria_selected: Option<bool>,
    aria_active_descendant: bool,
}

impl Behavior {
    /// Whether anything asked for a pointer listener, and so for the box every
    /// pointer position is reported against.
    fn wants_pointer_geometry(&self) -> bool {
        !self.on_mouse_down.is_empty()
            || !self.on_mouse_up.is_empty()
            || self.on_mouse_down_out.is_some()
            || self.on_scroll_wheel.is_some()
            || self.on_pinch.is_some()
            || self.on_hover.is_some()
    }

    fn needs_identity(&self) -> bool {
        self.key.is_some()
            || self.on_click.is_some()
            || self.on_size_change.is_some()
            || self.scroll_x
            || self.scroll_y
            || self.focus_handle.is_some()
            || self.tooltip.is_some()
            || self.tab_index.is_some()
            || self.tab_stop.is_some()
            || self.role.is_some()
            || self.aria_selected.is_some()
            || self.aria_active_descendant
            || self.on_mouse_move.is_some()
            || self.wants_pointer_geometry()
            || self.on_key_down.is_some()
            || self.on_drop.is_some()
            || self.drag_paths.is_some()
            || self.on_key_up.is_some()
            || self.on_modifiers_changed.is_some()
            || !self.on_action.is_empty()
            || self.key_context.is_some()
    }
}

/// Replay an immutable snapshot. The VM need not rebuild it for a repaint.
pub fn materialize(
    runtime: &Rc<ShellRuntime>,
    snapshot: &RenderSnapshot,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let ambient = window.text_style().color;
    let metrics = runtime.metrics();
    metrics.time_materialize(|| {
        materialize_node(
            runtime,
            Some(snapshot),
            snapshot.arena(),
            snapshot.root(),
            ambient,
            window,
            cx,
        )
    })
}

/// Builds the same eager element tree as a view render, preserving registered
/// component failures for a source check instead of only showing a fallback.
/// Deferred slots, nested views, and layout callbacks are not driven here.
pub(crate) fn try_materialize(
    runtime: &Rc<ShellRuntime>,
    snapshot: &RenderSnapshot,
    window: &mut Window,
    cx: &mut App,
) -> anyhow::Result<AnyElement> {
    build::check(|| materialize(runtime, snapshot, window, cx))
}

/// The caller times lazy script execution and this temporary arena together.
pub(crate) fn materialize_subtree(
    runtime: &Rc<ShellRuntime>,
    arena: &SpecArena,
    root: SpecId,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let ambient = window.text_style().color;
    materialize_node(runtime, None, arena, root, ambient, window, cx)
}

pub(crate) fn try_materialize_subtree(
    runtime: &Rc<ShellRuntime>,
    arena: &SpecArena,
    root: SpecId,
    window: &mut Window,
    cx: &mut App,
) -> anyhow::Result<AnyElement> {
    build::subtree(|| materialize_subtree(runtime, arena, root, window, cx))
}

// Carry text color down the tree before GPUI resolves styles so icons inherit it.
fn materialize_node(
    runtime: &Rc<ShellRuntime>,
    snapshot: Option<&RenderSnapshot>,
    arena: &SpecArena,
    id: SpecId,
    inherited: gpui::Hsla,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Some(node) = arena.node(id) else {
        return div().into_any_element();
    };
    let Some(component) = node.component().cloned() else {
        return div().into_any_element();
    };

    let (mut refinement, mut behavior, states, motions, slot_specs) = resolve_ops(arena, node);
    let motion_identity = motion_element_id(id, behavior.key.clone(), &component);
    apply_motion(motion_identity, &motions, &mut refinement, window, cx);
    let svg_animation = if matches!(component, Component::Svg(_)) {
        svg_animation(&mut behavior, &mut refinement)
    } else {
        None
    };
    let frame_text = apply_loops(&behavior, &mut refinement, window, cx);
    let inherited = refinement.text.color.unwrap_or(inherited);

    let source = RenderNode {
        runtime,
        snapshot,
        arena,
        node,
        id,
        inherited,
    };
    let children: Children = if let Some((current, list)) = frame_text {
        smallvec::smallvec![SharedString::from(list[current].clone()).into_any_element()]
    } else if takes_typed_children(&component) || matches!(component, Component::Registered(_)) {
        Children::new()
    } else {
        source.children(node, window, cx)
    };

    let slots = slots::build(&source, &component, behavior.open, &slot_specs, window, cx);
    let parts = Box::new(MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        slots,
        slot_specs,
        svg_animation,
    });
    materialize_component(source, component, parts, window, cx)
}

struct MaterializeParts {
    refinement: StyleRefinement,
    behavior: Behavior,
    states: StateStyles,
    children: Children,
    slots: Slots,
    slot_specs: SlotSpecs,
    svg_animation: Option<gpui::TimedTransformation>,
}

impl MaterializeParts {
    fn keyed(&self, name: &str, accessibility: &[&str]) -> &Behavior {
        warn_ignored_key(&self.behavior, name);
        warn_unhonoured_a11y(&self.behavior, name, accessibility);
        &self.behavior
    }

    fn stateful<E: StatefulInteractiveElement>(&self, element: E) -> E {
        with_active_and_focus(with_hover(element, &self.states), &self.states)
    }

    fn control<E>(self: Box<Self>, runtime: &Rc<ShellRuntime>, element: E) -> AnyElement
    where
        E: Styled + ParentElement + StatefulInteractiveElement + IntoElement + 'static,
    {
        let element = with_input_handlers(element, &self.behavior, runtime);
        self.finish(element)
    }

    fn finish<E>(self: Box<Self>, element: E) -> AnyElement
    where
        E: Styled + ParentElement + IntoElement + 'static,
    {
        finish(element, self.refinement, self.children)
    }
}

fn finish<E>(mut element: E, refinement: StyleRefinement, children: Children) -> AnyElement
where
    E: Styled + ParentElement + IntoElement + 'static,
{
    element.style().refine(&refinement);
    element.extend(children);
    element.into_any_element()
}

/// Applies the state refinements a component supports.
///
/// `active` needs a stable element identity, which only a `Stateful` element
/// has; `div()` becomes stateful lazily and Button already is, so the two arms
/// differ. Components that are not interactive silently ignore state styles
/// rather than failing the render — the script gets a `tracing` warning.
fn with_hover<E: InteractiveElement>(element: E, states: &StateStyles) -> E {
    match states.hover.clone() {
        Some(hover) => element.hover(move |mut style| {
            style.refine(&hover);
            style
        }),
        None => element,
    }
}

fn with_active_and_focus<E: StatefulInteractiveElement>(element: E, states: &StateStyles) -> E {
    let mut element = element;
    if let Some(active) = states.active.clone() {
        element = element.active(move |mut style| {
            style.refine(&active);
            style
        });
    }
    if let Some(focus) = states.focus.clone() {
        element = element.focus(move |mut style| {
            style.refine(&focus);
            style
        });
    }
    element
}

/// A control that already takes an identity from `new(id)` has nowhere to put a
/// second one. Saying so beats dropping it without a word.
fn warn_ignored_key(behavior: &Behavior, component: &str) {
    if let Some(key) = &behavior.key {
        tracing::warn!(
            "id(\"{key}\") is ignored on a {component}: it is already identified by the id \
             passed to {component}.new(...)"
        );
    }
}

/// The script's name for an element, or its address in the description.
fn element_id(id: SpecId, key: Option<SharedString>) -> gpui::ElementId {
    match key {
        Some(key) => gpui::ElementId::Name(key),
        None => gpui::ElementId::NamedInteger("gpui-shell".into(), id as u64),
    }
}
