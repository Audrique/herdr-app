use crate::tests::render::{COUNTER, ENTRY};
use crate::tests::window::blank_window;
use crate::{ScriptView, ShellRuntime};
use gpui::{AppContext as _, TestAppContext, VisualTestContext};
use std::rc::Rc;

fn effect_view(
    cx: &mut TestAppContext,
    runtime: &Rc<ShellRuntime>,
) -> (VisualTestContext, gpui::Entity<ScriptView>) {
    let mut context = blank_window(cx);
    let source = runtime.load_source(ENTRY, COUNTER).unwrap();
    let view = context.update(|window, cx| {
        let object = runtime.instantiate(&source, window, cx).unwrap();
        cx.new(|_| ScriptView::new(runtime.clone(), object))
    });
    (context, view)
}

#[gpui::test]
fn app_effect_replacement_stops_if_cleanup_retires_its_owner(cx: &mut TestAppContext) {
    use crate::{components::registry::ComponentAppEffects, runtime::ApplicationGeneration};
    use std::cell::Cell;

    cx.update(crate::init);
    let runtime = ShellRuntime::new_isolated().unwrap();
    let (mut context, view) = effect_view(cx, &runtime);
    let application = ApplicationGeneration::new(1);
    let effects = ComponentAppEffects::new(&runtime, application.clone(), view.downgrade());
    let owner = application.clone();
    context.update(|window, cx| {
        effects
            .replace("menu", "one", window, cx, move |_| {
                Box::new(move |_| owner.retire())
            })
            .unwrap();
    });
    context.run_until_parked();
    let installed = Rc::new(Cell::new(false));
    let second = installed.clone();
    context.update(|window, cx| {
        effects
            .replace("menu", "two", window, cx, move |_| {
                second.set(true);
                Box::new(|_| {})
            })
            .unwrap();
    });
    context.run_until_parked();
    assert!(!application.is_active());
    assert!(
        !installed.get(),
        "replacement installed after cleanup retired its application"
    );
}

#[gpui::test]
fn an_app_effect_retired_during_install_releases_its_native_state_once(cx: &mut TestAppContext) {
    use crate::{components::registry::ComponentAppEffects, runtime::ApplicationGeneration};
    use std::cell::Cell;

    cx.update(crate::init);
    let runtime = ShellRuntime::new_isolated().unwrap();
    let (mut context, view) = effect_view(cx, &runtime);
    let application = ApplicationGeneration::new(1);
    let effects = ComponentAppEffects::new(&runtime, application.clone(), view.downgrade());
    let owner = runtime.clone();
    let count = Rc::new(Cell::new(0));
    let cleaned = count.clone();
    context.update(|window, cx| {
        effects
            .replace("menu", "one", window, cx, move |cx| {
                owner.release_application_generation(&application, cx);
                Box::new(move |cx| {
                    owner.release_application_generation(&application, cx);
                    cleaned.set(cleaned.get() + 1);
                })
            })
            .unwrap();
    });
    context.run_until_parked();
    drop(view);
    context.run_until_parked();
    assert_eq!(count.get(), 1);
}

#[gpui::test]
fn retiring_an_application_generation_runs_its_app_effect_cleanups(cx: &mut TestAppContext) {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    cx.update(crate::init);
    let runtime = ShellRuntime::new_isolated().unwrap();
    let temp = crate::tests::TempTree::new("app-effect-retire");
    let directory = temp.path();
    std::fs::write(
        directory.join("main.js"),
        "export default class Effectful { render() { return \"effect\"; } }\n",
    )
    .unwrap();

    let mut context = blank_window(cx);
    let view_type = context
        .update(|window, cx| {
            let (_scope, _) = crate::runtime::scope::enter_runtime(
                &runtime,
                window,
                cx,
                crate::runtime::scope::ScopePhase::Event,
                None,
            );
            runtime.load_app(directory, "main.js")
        })
        .unwrap();
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .unwrap();
    let application = object.application_generation().unwrap();
    let runtime_for_view = runtime.clone();
    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime_for_view, object)));

    let installs = Arc::new(AtomicUsize::new(0));
    let cleanups = Arc::new(AtomicUsize::new(0));
    let install_count = installs.clone();
    let cleanup_count = cleanups.clone();
    context
        .update(|window, cx| {
            crate::components::registry::ComponentAppEffects::new(
                &runtime,
                application.clone(),
                view.downgrade(),
            )
            .replace("menu-bar", "revision-1", window, cx, move |_| {
                install_count.fetch_add(1, Ordering::SeqCst);
                Box::new(move |_: &mut gpui::App| {
                    cleanup_count.fetch_add(1, Ordering::SeqCst);
                })
            })
        })
        .unwrap();
    context.run_until_parked();
    assert_eq!(
        installs.load(Ordering::SeqCst),
        1,
        "the effect must install"
    );
    assert_eq!(
        cleanups.load(Ordering::SeqCst),
        0,
        "an installed effect stays installed while its generation is live"
    );

    context.update(|_, cx| runtime.release_application_generation(&application, cx));

    assert_eq!(
        cleanups.load(Ordering::SeqCst),
        1,
        "retiring the generation must run the cleanup, not wait for the view"
    );
}
