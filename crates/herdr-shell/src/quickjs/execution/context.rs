use crate::quickjs::views::nested::Mutation;
use crate::runtime::scope::ScopePhase;
use crate::runtime::{ApplicationGeneration, scope};
use crate::view::ScriptView;
use gpui::{App, Entity, WeakEntity};
use rquickjs::function::{Func, Opt};
use rquickjs::{Ctx, Exception, Function, Object, Result as JsResult, Value};
use std::rc::Rc;

/// How a `cx` reaches the host call it speaks for.
///
/// GPUI draws this line with the borrow checker: `App` and `Context<T>` are
/// borrows that cannot outlive their call, and `AsyncApp` is the one flavor you
/// may hold across an `await`. A script has no borrow checker, so the same line
/// is drawn at run time — and it is the *only* difference between the two
/// kinds of `cx`. Every member gates on [`ContextBinding::check`] and then does
/// the same ambient work, so the two cannot drift apart.
#[derive(Clone)]
pub(crate) enum ContextBinding {
    /// One host call, named by its generation. Refuses once that call has
    /// returned, which is what catches a `cx` stashed in a closure and used
    /// from a later frame.
    Call(u64),
    /// Whichever host call is running now. Survives an `await`, because it
    /// names no frame that could go stale — the mirror of GPUI's `AsyncApp`.
    Ambient,
    /// A task's or timer handler's `cx`: ambient, but it belongs to the view
    /// that owns the task. A promise settled by another view resumes the task
    /// inside that view's call, so "the running view" is the wrong answer
    /// there. It refuses once its build is replaced or closed, which is what
    /// ends a replaced build's loop on its next `cx` use. Not on `cancel()`: a
    /// timer that stops itself still redraws on its way out.
    Task(Rc<TaskBinding>),
}

pub(crate) struct TaskBinding {
    pub(crate) owner: Option<WeakEntity<ScriptView>>,
    pub(crate) application: Option<std::rc::Weak<ApplicationGeneration>>,
}

impl TaskBinding {
    pub(in crate::quickjs) fn ended(&self) -> bool {
        self.application
            .as_ref()
            .is_some_and(|generation| generation.upgrade().is_none_or(|g| !g.is_active()))
    }

    /// The view a bare `cx.notify()` redraws: the owner; the running view only
    /// for a task that never had one (`owner: null`, module top level).
    pub(in crate::quickjs) fn view(&self) -> Option<Entity<ScriptView>> {
        match &self.owner {
            Some(owner) => owner.upgrade(),
            None => scope::current_view(),
        }
    }
}

impl ContextBinding {
    /// Refuses a `cx` that cannot speak for a live call, before any member acts.
    pub(in crate::quickjs) fn check(&self, ctx: &Ctx<'_>) -> JsResult<()> {
        self.with_app(ctx, |_| ())
    }

    /// The `App` of the call this `cx` speaks for.
    pub(in crate::quickjs) fn with_app<R>(
        &self,
        ctx: &Ctx<'_>,
        body: impl FnOnce(&mut App) -> R,
    ) -> JsResult<R> {
        match self {
            Self::Call(generation) => scope::with_context(*generation, |_, app| body(app))
                .map_err(|error| Exception::throw_type(ctx, &error.to_string())),
            Self::Task(task) if task.ended() => Err(Exception::throw_type(
                ctx,
                "this cx belongs to a build of the script that was reloaded or closed; its \
                 tasks have to stop",
            )),
            Self::Ambient | Self::Task(_) => scope::with_current_app(body).ok_or_else(|| {
                Exception::throw_type(
                    ctx,
                    "this cx has no host call to speak for. An async cx works inside the task \
                     that owns it — from a handler the scheduler resumed — not from a bare \
                     promise callback or after the task was cancelled.",
                )
            }),
        }
    }
}

/// One chord, spelled the same way on every platform.
///
/// Not `Keystroke::unparse`, and the difference is the whole point of this
/// function. GPUI spells the platform modifier for the platform it was built
/// for — `cmd-` on macOS, `super-` on Linux, `win-` on Windows — which is right
/// for a keymap a person reads and wrong for a string a program compares.
/// A script is one file running on all three, so
///
/// ```js
/// if (event.keystroke === "cmd-s") this.save();
/// ```
///
/// would work on macOS and silently do nothing everywhere else. That failure
/// is invisible in review and invisible in a test suite that runs on one
/// platform.
///
/// `cmd` is the spelling because the other side of this API already accepts it
/// everywhere: `Keystroke::parse`, which `cx.bind_keys` goes through, takes
/// `cmd`, `super` and `win` on every platform. Picking the one that parses
/// everywhere makes a binding and the event it produces agree by construction.
///
/// The modifier order is GPUI's own, so a chord that round-trips through
/// `parse` comes back identical.
pub(in crate::quickjs) fn script_keystroke(keystroke: &gpui::Keystroke) -> String {
    let mut out = String::new();
    if keystroke.modifiers.function {
        out.push_str("fn-");
    }
    if keystroke.modifiers.control {
        out.push_str("ctrl-");
    }
    if keystroke.modifiers.alt {
        out.push_str("alt-");
    }
    if keystroke.modifiers.platform {
        out.push_str("cmd-");
    }
    if keystroke.modifiers.shift {
        out.push_str("shift-");
    }
    out.push_str(&keystroke.key);
    out
}

/// Implements `globalThis.__async_cx()` for any active JS lifetime.
pub(in crate::quickjs) fn async_context_object<'js>(ctx: Ctx<'js>) -> JsResult<Object<'js>> {
    context_object(&ctx, ContextBinding::Ambient)
}

/// The script-side `cx`.
///
/// It carries no state a script can reach — only the binding above, closed over
/// by the members — so `Object.keys(cx)` still shows nothing but methods and a
/// generation cannot be forged.
pub(in crate::quickjs) fn context_object<'js>(
    ctx: &Ctx<'js>,
    binding: ContextBinding,
) -> JsResult<Object<'js>> {
    let object = Object::new(ctx.clone())?;

    let module: Object = ctx.globals().get("__gpui")?;
    let members: Function = module.get("__context_members")?;
    let check = Func::from({
        let binding = binding.clone();
        move |ctx: Ctx<'_>| -> JsResult<()> { binding.check(&ctx) }
    });
    let members: Object = members.call((check,))?;
    for name in members.keys::<String>() {
        let name = name?;
        let member: Value = members.get(&name as &str)?;
        object.set(name, member)?;
    }
    let notify_binding = binding.clone();
    let stop_binding = binding.clone();
    object.set(
        "notify",
        Func::from(
            move |ctx: Ctx<'_>, target: Opt<Value<'_>>| -> JsResult<()> {
                let binding = &notify_binding;
                let phase = scope::current_phase();
                if !phase.is_some_and(ScopePhase::allows_notify) {
                    let api = if target.0.as_ref().is_some_and(|value| !value.is_undefined()) {
                        "cx.notify(entity)"
                    } else {
                        "cx.notify()"
                    };
                    return Err(Exception::throw_type(
                        &ctx,
                        &format!(
                            "{api} is not allowed during the `{}` phase; \
                         request a re-render from an event handler instead",
                            phase.map(ScopePhase::as_str).unwrap_or("none")
                        ),
                    ));
                }

                let current = match binding {
                    ContextBinding::Task(task) => task.view(),
                    _ => scope::current_view(),
                };
                let target = match target.0 {
                    None => None,
                    Some(value) if value.is_undefined() => None,
                    Some(value) => {
                        let object = value.as_object().ok_or_else(|| {
                            Exception::throw_type(&ctx, "cx.notify(entity) expects an Entity")
                        })?;
                        let branded = object.get::<_, bool>("__entity").unwrap_or(false);
                        let token = object.get::<_, u32>("__handle").map_err(|_| {
                            Exception::throw_type(&ctx, "cx.notify(entity) expects an Entity")
                        })?;
                        if !branded {
                            return Err(Exception::throw_type(
                                &ctx,
                                "cx.notify(entity) expects an Entity",
                            ));
                        }
                        Some(token)
                    }
                };
                let notify_ctx = ctx.clone();
                binding.with_app(&ctx, move |app| -> JsResult<()> {
                    let view = match target {
                        None => current,
                        Some(token) => {
                            let current = current.as_ref().ok_or_else(|| {
                                Exception::throw_type(
                                    &notify_ctx,
                                    "cx.notify(entity) requires a current script view",
                                )
                            })?;
                            let runtime = { current.read(app).runtime() };
                            runtime.queue_nested_mutation(&notify_ctx, token, Mutation::Notify)?;
                            None
                        }
                    };
                    if let Some(view) = view {
                        // Two halves, and both matter. Invalidating says the script
                        // description may have moved, which is the only thing that
                        // lets the next frame enter the VM; notifying hands the
                        // scheduling and coalescing of that frame back to GPUI.
                        view.update(app, |view, cx| view.refresh(cx));
                    }
                    Ok(())
                })?
            },
        ),
    )?;

    // GPUI dispatches an event to every handler on the path unless one of them
    // says otherwise, so a script that puts a handler on a row inside a list
    // hears both. These are the two halves of `App`'s own answer to that, under
    // their own names — the mirror is exact, so what a script learns here is
    // what GPUI documents.
    object.set(
        "stop_propagation",
        Func::from(move |ctx: Ctx<'_>| -> JsResult<()> {
            stop_binding.with_app(&ctx, |app| app.stop_propagation())
        }),
    )?;
    object.set(
        "propagate",
        Func::from(move |ctx: Ctx<'_>| -> JsResult<()> {
            binding.with_app(&ctx, |app| app.propagate())
        }),
    )?;

    object.set(
        "phase",
        Func::from(|| {
            scope::current_phase()
                .map(ScopePhase::as_str)
                .unwrap_or("none")
                .to_owned()
        }),
    )?;

    Ok(object)
}
