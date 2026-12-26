pub(in crate::quickjs) mod methods;

pub(in crate::quickjs) mod arguments;
pub(in crate::quickjs) mod constructors;
pub(in crate::quickjs) mod dispatch;
pub(in crate::quickjs) mod lists;
pub(in crate::quickjs) mod recording;
pub(in crate::quickjs) mod templates;
use crate::materialize::style;
use crate::quickjs::ShellRuntime;
use crate::quickjs::elements::arguments::StyleArgument;
use crate::runtime::value::Bridged;
use crate::view::spec::{Component, SpecArena, SpecId, SpecOp};
use anyhow::Result;
use rquickjs::{Ctx, Exception, Result as JsResult, Value};
use smallvec::SmallVec;

/// The spec a `render` returned.
///
/// A retained child view counts, the way an `Entity<V>` is itself renderable in
/// GPUI: a view whose whole job is to hold one child should be able to say so
/// by returning it, rather than wrapping it in a container it does not want.
pub(in crate::quickjs) fn element_id(ctx: &Ctx<'_>, value: &Value<'_>) -> JsResult<SpecId> {
    // A string is an element, so a view whose whole output is a word may say so
    // — `render` returns `impl IntoElement` in GPUI, and `&str` implements it.
    if value.as_string().is_some() {
        let make: rquickjs::Function = ctx.globals().get("__text")?;
        return make.call((value.get::<String>()?,));
    }
    let Some(object) = value.as_object() else {
        return Err(Exception::throw_type(
            ctx,
            "render(cx) must return an element, an Entity, or a string",
        ));
    };
    if let Ok(id) = object.get::<_, u32>("__id") {
        return Ok(id as SpecId);
    }
    if object.get::<_, bool>("__entity").unwrap_or(false) {
        let child_view: rquickjs::Function = ctx.globals().get("__child_view")?;
        let handle: u32 = object.get("__handle")?;
        return child_view.call((handle,));
    }
    value
        .as_object()
        .and_then(|object| object.get::<_, u32>("__id").ok())
        .ok_or_else(|| {
            Exception::throw_type(
                ctx,
                "render(cx) must return an element, an Entity, or a string",
            )
        })
}

impl ShellRuntime {
    /// Opens a detached node that collects the declarations of one state style.
    pub(in crate::quickjs) fn begin_state(
        &self,
        ctx: &Ctx<'_>,
        id: SpecId,
        name: &str,
    ) -> JsResult<SpecId> {
        let interned = match name {
            "hover" => "hover",
            "active" => "active",
            "focus" => "focus",
            // Not a runtime state, but the same mechanism: a detached node
            // collecting ordinary style methods. A `SliderIndicator` draws its
            // filled part from this one.
            "range_style" => "range_style",
            // An `OtpInput`'s three: one template for every cell, one layered
            // on the cell taking the next digit, and one for the caret in it.
            "cell_style" => "cell_style",
            "cell_active_style" => "cell_active_style",
            "caret_style" => "caret_style",
            other => {
                return Err(Exception::throw_type(
                    ctx,
                    &format!(
                        "unknown state style `{other}`; expected hover, active, focus, \
                         range_style, cell_style, cell_active_style or caret_style"
                    ),
                ));
            }
        };

        let node = self.arena.borrow_mut().push(Component::Div);
        self.arena
            .borrow_mut()
            .claim(node)
            .map_err(|error| Exception::throw_type(ctx, &error.to_string()))?;
        self.push_op_checked(ctx, self.push_op(id, SpecOp::StateStyle(interned, node)))?;
        Ok(node)
    }

    /// Fills a named element slot, detaching the element from the tree.
    ///
    /// The same `claim` a state style's declarations use: an element a
    /// component renders in a place of its own must not also be rendered among
    /// its children, and a script that tries to use it twice gets an error
    /// rather than a duplicate.
    pub(in crate::quickjs) fn fill_slot(
        &self,
        ctx: &Ctx<'_>,
        id: SpecId,
        name: &str,
        element: SpecId,
    ) -> JsResult<()> {
        let interned = match name {
            "content" => "content",
            "image" => "image",
            "fallback" => "fallback",
            "header" => "header",
            "footer" => "footer",
            "panel" => "panel",
            "trigger" => "trigger",
            // A number input's three. Unlike the two above, none of them is
            // optional in practice: base's step buttons are unstyled, so an
            // undecorated one is invisible and unhittable, and the frame has no
            // editor of its own.
            "input" => "input",
            "decrement_button" => "decrement_button",
            "increment_button" => "increment_button",
            other => {
                return Err(Exception::throw_type(
                    ctx,
                    &format!("unknown element slot `{other}`"),
                ));
            }
        };

        self.arena
            .borrow_mut()
            .claim(element)
            .map_err(|error| Exception::throw_type(ctx, &error.to_string()))?;
        self.push_op_checked(ctx, self.push_op(id, SpecOp::Slot(interned, element)))
    }

    pub(in crate::quickjs) fn push_node(&self, component: Component) -> SpecId {
        self.arena.borrow_mut().push(component)
    }

    /// Records an element for a component the bindings build themselves.
    pub(crate) fn push_component(&self, component: Component) -> SpecId {
        self.push_node(component)
    }

    /// The description being recorded, for a binding whose node needs a check
    /// the arena is the one holding — a dock area, which may be mounted once.
    pub(crate) fn arena_mut(&self) -> std::cell::RefMut<'_, SpecArena> {
        self.arena.borrow_mut()
    }

    pub(in crate::quickjs) fn push_op(
        &self,
        id: SpecId,
        op: SpecOp,
    ) -> Result<(), crate::view::spec::SpecError> {
        self.arena.borrow_mut().push_op(id, op)
    }

    /// Adds an element to another element's children.
    pub(in crate::quickjs) fn attach(
        &self,
        ctx: &Ctx<'_>,
        id: SpecId,
        child: SpecId,
    ) -> JsResult<()> {
        // A `resizable_panel()` is not an element anywhere else: base's panel
        // reads its size out of the group's state and panics outright without
        // one. Refused here, where the script can be pointed at the line that
        // did it, rather than at paint time.
        let orphan = {
            let arena = self.arena.borrow();
            let component = |node| {
                arena
                    .node(node)
                    .and_then(crate::view::spec::SpecNode::component)
            };
            matches!(component(child), Some(Component::ResizablePanel))
                && !matches!(component(id), Some(Component::Resizable(..)))
        };
        if orphan {
            return Err(Exception::throw_type(
                ctx,
                "resizable_panel() belongs to an h_resizable() or v_resizable(): its size \
                 and its drag handle are the group's. Use a div() here instead",
            ));
        }
        let attached = self.arena.borrow_mut().attach(id, child);
        self.push_op_checked(ctx, attached)
    }

    /// Records a style method that takes an argument, addressed by index.
    ///
    /// The dispatch `apply` would do for the same call has already happened:
    /// the prelude closed over the position in the parametric table when it
    /// bound the method, so this resolves a name by indexing rather than by
    /// looking a string up.
    pub(in crate::quickjs) fn apply_param_style(
        &self,
        ctx: &Ctx<'_>,
        id: SpecId,
        index: usize,
        value: Option<StyleArgument>,
    ) -> JsResult<()> {
        let name = style::param_style_at(index)
            .ok_or_else(|| Exception::throw_type(ctx, "unknown element method"))?;
        let value = match value {
            Some(StyleArgument::Value(value)) => value,
            // The value is not known yet, so neither is whether it is valid.
            // A placeholder is recorded, the position is noted, and the same
            // `style::apply_param` check runs at instantiation with the real
            // argument in hand — so a bad colour still reports, one call later.
            Some(StyleArgument::Slot(argument)) => {
                let placeholder: SmallVec<[Bridged; 2]> = smallvec::smallvec![Bridged::Nil];
                self.push_op_checked(ctx, self.push_op(id, SpecOp::ParamStyle(name, placeholder)))?;
                return self.record_slot_at_last_op(ctx, id, 0, argument);
            }
            Some(StyleArgument::Handler) => {
                return Err(Exception::throw_type(
                    ctx,
                    &format!("`{name}` does not take a function"),
                ));
            }
            // Said by the same code that says it for every other bound method,
            // so a missing argument reads the same wherever it is missed.
            None => {
                let error = crate::runtime::value::arg(&[], 0, name)
                    .expect_err("argument 0 of an empty list is always missing");
                return Err(Exception::throw_type(ctx, error.message()));
            }
        };

        let args: SmallVec<[Bridged; 2]> = smallvec::smallvec![value];
        // Validate eagerly so a bad argument reports at the call site instead
        // of surfacing during materialize.
        style::apply_param(name, &args, Default::default())
            .map_err(|error| Exception::throw_type(ctx, error.message()))?;
        self.push_op_checked(ctx, self.push_op(id, SpecOp::ParamStyle(name, args)))
    }

    pub(in crate::quickjs) fn push_op_checked<E: std::fmt::Display>(
        &self,
        ctx: &Ctx<'_>,
        result: Result<(), E>,
    ) -> JsResult<()> {
        result.map_err(|error| Exception::throw_type(ctx, &error.to_string()))
    }
}
