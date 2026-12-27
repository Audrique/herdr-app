pub(in crate::quickjs) mod methods;

pub(in crate::quickjs) mod arguments;
pub(in crate::quickjs) mod constructors;
mod dispatch;
mod properties;
pub(in crate::quickjs) mod recording;
use crate::components::style;
use crate::quickjs::ShellRuntime;
use crate::view::spec::methods::BuilderMethod;
use crate::view::spec::{Component, SpecArena, SpecId, SpecOp, SpecRoot};
use arguments::{Argument, ElementId};
use rquickjs::{Ctx, Exception, Result as JsResult, Value};

impl ShellRuntime {
    pub(in crate::quickjs) fn rendered_root(
        &self,
        ctx: &Ctx<'_>,
        value: &Value<'_>,
    ) -> JsResult<SpecRoot> {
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
        let Some(BuilderMethod::StateStyle(state)) = BuilderMethod::parse(name) else {
            return Err(Exception::throw_type(
                ctx,
                &format!("unknown state style `{name}`"),
            ));
        };
        let node = self.push_node(Component::Div);
        self.record_op(ctx, id, SpecOp::StateStyle(state, node))?;
        Ok(node)
    }

    pub(in crate::quickjs) fn push_node(&self, component: Component) -> SpecId {
        self.arena.borrow_mut().push(component)
    }

    /// The description being recorded, for a binding whose node needs a check
    /// the arena is the one holding — a dock area, which may be mounted once.
    pub(crate) fn arena_mut(&self) -> std::cell::RefMut<'_, SpecArena> {
        self.arena.borrow_mut()
    }

    fn record_op(&self, ctx: &Ctx<'_>, id: SpecId, op: SpecOp) -> JsResult<()> {
        self.arena
            .borrow_mut()
            .push_op(id, op)
            .map_err(|error| Exception::throw_type(ctx, &error.to_string()))
    }

    /// Adds an element to another element's children.
    pub(in crate::quickjs) fn attach(
        &self,
        ctx: &Ctx<'_>,
        id: SpecId,
        child: SpecId,
    ) -> JsResult<()> {
        // A panel reads its size from the group and would panic on its own.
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
        self.arena
            .borrow_mut()
            .attach(id, child)
            .map_err(|error| Exception::throw_type(ctx, &error.to_string()))
    }

    fn record_param_style(
        &self,
        ctx: &Ctx<'_>,
        id: SpecId,
        parameter: &'static style::Parameter,
        value: Option<Argument>,
    ) -> JsResult<()> {
        let name = parameter.name;
        let value = match value {
            Some(Argument::Value(value)) => value,
            Some(Argument::Handler(_)) => {
                return Err(Exception::throw_type(
                    ctx,
                    &format!("`{name}` does not take a function"),
                ));
            }
            None => {
                return Err(Exception::throw_type(
                    ctx,
                    &format!("`{name}` expects at least 1 argument(s), got 0"),
                ));
            }
        };
        // Report invalid values at the call site while the script stack is available.
        parameter
            .validate(&value)
            .map_err(|error| Exception::throw_type(ctx, error.message()))?;
        self.record_op(ctx, id, SpecOp::ParamStyle(parameter, value))
    }
}
