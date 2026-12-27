use crate::quickjs::{ShellRuntime, ViewObject, ViewType};
use crate::quickjs::{
    bindings::dock,
    execution::values::{JsonPayload, to_json},
};
use crate::runtime::scope;
use crate::runtime::scope::ScopePhase;
use crate::view::ScriptView;
use gpui::{App, Entity, Window};
use rquickjs::function::This;
use rquickjs::{Ctx, Exception, Function, Result as JsResult, Value};
use std::rc::Rc;

impl ShellRuntime {
    /// Teaches the panel registry to rebuild `panel` from `class`, and answers
    /// with the interned name it registered under.
    pub(crate) fn register_panel_class(
        self: &Rc<Self>,
        ctx: &Ctx<'_>,
        panel: &str,
        view_type: ViewType,
    ) -> JsResult<String> {
        let policy = scope::current_policy().ok_or_else(|| {
            Exception::throw_type(
                ctx,
                "DockArea.register_panel(name, Class) needs a live host call; call it from init() or an event handler",
            )
        })?;
        let application = policy.application().to_owned();
        let script = Rc::new(dock::ScriptPanelClass::new(
            Rc::downgrade(self),
            view_type,
            policy,
        ));

        let name = scope::with_current_app(|cx| {
            crate::view::dock::register_panel(&application, panel, script.clone(), cx)
        })
        .ok_or_else(|| {
            Exception::throw_type(
                ctx,
                "DockArea.register_panel(name, Class) needs a live host call; call it from init() or an event handler",
            )
        })?;

        self.panel_scripts
            .borrow_mut()
            .insert(name.to_owned(), script);
        Ok(name.to_owned())
    }

    /// The script behind an already-registered panel name.
    ///
    /// A panel the script *adds* gets the same `serialize`/`deserialize` hooks
    /// a restored one does — otherwise a layout would round-trip only after a
    /// restart, which is the one time nobody is watching.
    pub(crate) fn panel_script(
        &self,
        name: &str,
    ) -> Option<Rc<dyn crate::view::dock::PanelScript>> {
        self.panel_scripts
            .borrow()
            .get(name)
            .map(|script| script.clone() as Rc<dyn crate::view::dock::PanelScript>)
    }

    /// One panel's `serialize()`, or `None` for a panel that has none.
    ///
    /// No scope is opened, and none can be: `Panel::dump` is a read, so there
    /// is no `&mut Window` to open one with. A `serialize()` that calls back
    /// into the host therefore fails the way any host call outside a scope
    /// does, which is the contract this method's caller documents.
    pub(crate) fn call_panel_serialize(&self, object: &ViewObject) -> Option<serde_json::Value> {
        let produced = self.with_js_nested(|ctx| {
            let instance = object.value.clone().restore(ctx)?;
            let Some(serialize) = instance.get::<_, Option<Function>>("serialize")? else {
                return Ok(None);
            };
            let produced: Value = serialize.call((This(instance),))?;
            if produced.is_null() || produced.is_undefined() {
                return Ok(None);
            }
            to_json(ctx, &produced).map(Some)
        });

        match produced {
            Ok(value) => value,
            Err(error) => {
                tracing::error!("error in a dock panel's serialize(): {error}");
                None
            }
        }
    }

    /// Hands a persisted payload to one panel's `deserialize(data)`.
    pub(crate) fn call_panel_deserialize(
        self: &Rc<Self>,
        view: &Entity<ScriptView>,
        data: &serde_json::Value,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (object, policy, application) = {
            let view = view.read(cx);
            (
                view.object().clone(),
                view.policy(),
                view.application_generation(),
            )
        };

        let (_guard, _) = scope::enter_with_application(
            self,
            window,
            cx,
            ScopePhase::Event,
            Some(view.clone()),
            policy,
            application,
        );

        let result = self.with_js_nested(|ctx| {
            let instance = object.value.clone().restore(ctx)?;
            let Some(deserialize) = instance.get::<_, Option<Function>>("deserialize")? else {
                return Ok(());
            };
            deserialize.call::<_, ()>((This(instance), JsonPayload(data)))
        });
        if let Err(error) = result {
            tracing::error!("error in a dock panel's deserialize(data): {error}");
        }
        // The view described itself before the payload arrived, so what it
        // described is now out of date.
        view.update(cx, |view, cx| view.refresh(cx));
    }
}
