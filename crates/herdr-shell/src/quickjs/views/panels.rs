//! The GPUI registry stores a name and a resolver. The runtime owns the
//! classes, so loading a saved layout cannot pick another copy's script.
use super::owner::Owner;
use crate::{
    quickjs::{
        ShellRuntime, ViewObject, ViewType,
        execution::values::{JsonPayload, to_json},
    },
    runtime::{
        ApplicationGeneration,
        entities::EntityHandle,
        scope::{self, ScopePhase},
    },
    view::{
        ScriptView,
        dock::{self, PanelScript},
    },
};
use gpui::{App, Entity, EntityId, Window};
use rquickjs::{Ctx, Exception, Function, Result as JsResult, Value, function::This};
use serde_json::Value as Json;
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
};

pub(in crate::quickjs) type PanelClasses = HashMap<&'static str, Vec<Rc<ScriptPanelClass>>>;

pub(in crate::quickjs) struct ScriptPanelClass {
    runtime: Weak<ShellRuntime>,
    view_type: RefCell<ViewType>,
    owner: Owner,
    // Restored panels have no JS handle to release when removed.
    built: RefCell<HashMap<EntityId, EntityHandle>>,
}

impl PanelScript for ScriptPanelClass {
    fn restore(
        &self,
        data: Option<&Json>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Entity<ScriptView>> {
        let runtime = self.runtime.upgrade()?;
        let view_type = self.view_type.borrow().clone();
        let handle = runtime
            .instantiate_nested_view(&view_type, self.owner.policy.clone(), None, window, cx)
            .map_err(|error| tracing::error!("a dock panel's script could not be built: {error}"))
            .ok()?;
        let view = runtime.entities().view(handle)?;
        self.built.borrow_mut().insert(view.entity_id(), handle);
        if let Some(data) = data {
            runtime.call_panel_deserialize(&view, data, window, cx);
        }
        Some(view)
    }

    // A layout dump only has shared access to App. No event scope can
    // be opened for serialize(), so it cannot call back into the host.
    fn serialize(&self, view: &Entity<ScriptView>, cx: &App) -> Option<Json> {
        let runtime = self.runtime.upgrade()?;
        let object = view.read(cx).object().clone();
        runtime.call_panel_serialize(&object)
    }

    fn release(&self, view: &Entity<ScriptView>, cx: &mut App) {
        let handle = self.built.borrow_mut().remove(&view.entity_id());
        if let (Some(handle), Some(runtime)) = (handle, self.runtime.upgrade()) {
            runtime.release_view_handle(handle, cx);
        }
    }
}

fn resolve_panel(name: &'static str) -> Option<Rc<dyn PanelScript>> {
    scope::current_runtime()?.panel_script(name)
}

impl ShellRuntime {
    pub(in crate::quickjs) fn register_panel_class(
        self: &Rc<Self>,
        ctx: &Ctx<'_>,
        panel: &str,
        view_type: ViewType,
    ) -> JsResult<String> {
        let missing_call = || {
            Exception::throw_type(
                ctx,
                "DockArea.register_panel(name, Class) needs a live host call; call it from init() or an event handler",
            )
        };
        let owner = Owner::current().ok_or_else(missing_call)?;
        let name = dock::panel_name(owner.policy.application(), panel);
        scope::with_current_app(|cx| dock::register_panel(name, resolve_panel, cx))
            .ok_or_else(missing_call)?;
        let mut registry = self.panel_scripts.borrow_mut();
        let classes = registry.entry(name).or_default();
        if let Some(class) = classes.iter().find(|class| class.owner.same_as(&owner)) {
            class.view_type.replace(view_type);
        } else {
            classes.push(Rc::new(ScriptPanelClass {
                runtime: Rc::downgrade(self),
                view_type: RefCell::new(view_type),
                owner,
                built: RefCell::default(),
            }));
        }
        Ok(name.to_owned())
    }

    pub(crate) fn panel_script(&self, name: &str) -> Option<Rc<dyn PanelScript>> {
        self.panel_scripts
            .borrow()
            .get(name)?
            .iter()
            .find(|class| class.owner.is_current())
            .map(|class| class.clone() as Rc<dyn PanelScript>)
    }

    pub(super) fn retire_panels(&self, application: &Rc<ApplicationGeneration>) {
        self.panel_scripts.borrow_mut().retain(|_, classes| {
            classes.retain(|class| {
                !class
                    .owner
                    .application
                    .as_ref()
                    .is_some_and(|app| Rc::ptr_eq(app, application))
            });
            !classes.is_empty()
        });
    }

    fn call_panel_serialize(&self, object: &ViewObject) -> Option<Json> {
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
    fn call_panel_deserialize(
        self: &Rc<Self>,
        view: &Entity<ScriptView>,
        data: &Json,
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
