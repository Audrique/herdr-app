pub(in crate::quickjs) mod methods;

pub(in crate::quickjs) mod arguments;
pub(in crate::quickjs) mod constructors;
pub(in crate::quickjs) mod dispatch;
pub(in crate::quickjs) mod recording;
use crate::materialize::style;
use crate::quickjs::ShellRuntime;
use crate::runtime::value::Bridged;
use crate::view::spec::{Component, SpecArena, SpecId, SpecOp};
use anyhow::Result;
use arguments::{Argument, ElementId};
use rquickjs::{Ctx, Exception, Result as JsResult, Value};
use smallvec::SmallVec;

impl ShellRuntime {
    pub(in crate::quickjs) fn rendered_root(
        &self,
        ctx: &Ctx<'_>,
        value: &Value<'_>,
    ) -> JsResult<SpecId> {
        let invalid = || {
            Exception::throw_type(
                ctx,
                "render(cx) must return an element, an Entity, or a string",
            )
        };
        let ElementId(id) = if let Some(text) = value.as_string() {
            let make: rquickjs::Function = ctx.globals().get("__text")?;
            make.call((text.to_string()?,))?
        } else {
            let object = value.as_object().ok_or_else(invalid)?;
            let id: Value = object.get("__id")?;
            if !id.is_undefined() {
                ElementId::parse(ctx, id.as_number())?
            } else if object.get::<_, Value>("__entity")?.as_bool() == Some(true) {
                let child_view: rquickjs::Function = ctx.globals().get("__child_view")?;
                let handle: u32 = object.get("__handle")?;
                child_view.call((handle,))?
            } else {
                return Err(invalid());
            }
        };
        let result = self.arena.borrow_mut().take_root(id);
        result.map_err(|error| Exception::throw_type(ctx, &error.to_string()))
    }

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
        self.push_op_checked(ctx, self.push_op(id, SpecOp::StateStyle(interned, node)))?;
        Ok(node)
    }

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
            let component = |node| arena.node(node).map(crate::view::spec::SpecNode::component);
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
        value: Option<Argument>,
    ) -> JsResult<()> {
        let name = style::param_style_at(index)
            .ok_or_else(|| Exception::throw_type(ctx, "unknown element method"))?;
        let value = match value {
            Some(Argument::Value(value)) => value,
            Some(Argument::Handler(_)) => {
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
