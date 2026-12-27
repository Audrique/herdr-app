use crate::quickjs::ShellRuntime;
use crate::runtime::scope::ScopePhase;
use crate::runtime::{ApplicationGeneration, scope};

use gpui::{TestAppContext, VisualTestContext};

#[test]
fn immutable_state_lookup_reports_reentrant_mutable_borrow() {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let handle = runtime
        .component_states
        .borrow_mut()
        .insert("State", None, Box::new(1usize))
        .unwrap();
    let _borrow = runtime.component_states.borrow_mut();

    let error = runtime
        .with_component_state::<usize, _>(handle, "State", |_| ())
        .unwrap_err();

    assert!(error.to_string().contains("already mutably borrowed"));
}

#[test]
fn root_drop_release_path_purges_generation_owned_state() {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let application = ApplicationGeneration::new(92);
    runtime
        .component_states
        .borrow_mut()
        .insert("State", Some(application.clone()), Box::new(()))
        .unwrap();

    runtime.release_application_generation_without_context(&application);

    assert_eq!(runtime.retained_component_state_count(), 0);
    assert!(!application.is_active());
}

#[test]
fn successful_reload_release_purges_old_generation_and_preserves_new() {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let old = ApplicationGeneration::new(94);
    let new = ApplicationGeneration::new(95);
    let old_handle = runtime
        .component_states
        .borrow_mut()
        .insert("State", Some(old.clone()), Box::new(1usize))
        .unwrap();
    let new_handle = runtime
        .component_states
        .borrow_mut()
        .insert("State", Some(new.clone()), Box::new(2usize))
        .unwrap();

    runtime.release_application_generation_without_context(&old);

    assert!(
        runtime
            .with_component_state::<usize, _>(old_handle, "State", |_| ())
            .is_err()
    );
    assert_eq!(
        runtime
            .with_component_state::<usize, _>(new_handle, "State", |value| *value)
            .unwrap(),
        2
    );
    assert!(new.is_active());
}

#[gpui::test]
fn generation_release_during_state_update_is_deferred_then_guaranteed(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let application = ApplicationGeneration::new(93);
    let handle = runtime
        .component_states
        .borrow_mut()
        .insert("State", Some(application.clone()), Box::new(1usize))
        .unwrap();
    for value in 1..crate::components::registry::MAX_RETAINED_COMPONENT_STATES {
        runtime
            .component_states
            .borrow_mut()
            .insert("State", Some(application.clone()), Box::new(value))
            .unwrap();
    }
    assert!(
        runtime
            .component_states
            .borrow_mut()
            .insert("State", None, Box::new(()))
            .is_err()
    );
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);

    context
        .update(|window, cx| {
            runtime.update_component_state::<usize, _>(
                handle,
                "State",
                window,
                cx,
                |value, _, _| {
                    *value += 1;
                    runtime.release_application_generation_without_context(&application);
                },
            )
        })
        .unwrap();

    assert_eq!(runtime.retained_component_state_count(), 0);
    assert!(!application.is_active());
    runtime
        .component_states
        .borrow_mut()
        .insert("State", None, Box::new(()))
        .expect("released generation must recover state capacity");
}

#[gpui::test]
fn state_update_reports_reentrant_immutable_borrow(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let handle = runtime
        .component_states
        .borrow_mut()
        .insert("State", None, Box::new(1usize))
        .unwrap();
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);
    let _borrow = runtime.component_states.borrow();

    let error = context
        .update(|window, cx| {
            runtime.update_component_state::<usize, _>(handle, "State", window, cx, |_, _, _| ())
        })
        .unwrap_err();

    assert!(error.to_string().contains("already borrowed"));
}

#[gpui::test]
fn state_update_is_rejected_under_render_authority(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let handle = runtime
        .component_states
        .borrow_mut()
        .insert("State", None, Box::new(1usize))
        .unwrap();
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);

    let error = context
        .update(|window, cx| {
            let (_scope, _) = scope::enter_runtime(&runtime, window, cx, ScopePhase::Render, None);
            runtime.update_component_state::<usize, _>(handle, "State", window, cx, |_, _, _| ())
        })
        .unwrap_err();

    assert!(
        error
            .to_string()
            .contains("cannot be updated during render")
    );
}
