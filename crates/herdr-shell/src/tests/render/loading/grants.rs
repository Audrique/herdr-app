use crate::ShellRuntime;
use crate::host::capability::Capabilities;
use crate::host::policy::Policy;
use crate::tests::window::blank_window;
use gpui::TestAppContext;
use std::path::PathBuf;
use std::rc::Rc;

/// Two runtimes coexist on one thread, each under its own authority.
///
/// This used to be refused: the grant and the store were thread state, so a
/// second runtime would silently run under the first one's permissions. They now
/// live on a `Policy` that travels on the call frame, so the two cannot collide
/// and the refusal has nothing left to protect.
#[gpui::test]
fn two_runtimes_share_a_thread_without_sharing_a_grant(cx: &mut TestAppContext) {
    cx.update(crate::init);

    let _first = ShellRuntime::new_isolated().expect("the first runtime");
    let _second = ShellRuntime::new_isolated().expect("the second runtime");
}

/// A scope opened under a policy answers `fs` with *that* grant.
///
/// This is the seam every capability check goes through, and the half of the
/// P0 fix that the scheduler's capture relies on: a task that kept its policy
/// is only correct if restoring that policy actually changes what the engine
/// sees.
#[gpui::test]
fn a_scope_answers_with_the_policy_it_was_opened_under(cx: &mut TestAppContext) {
    cx.update(crate::init);

    let mut context = blank_window(cx);

    crate::set_capabilities(Capabilities::new());
    let plugin = Rc::new(
        Policy::new().with_capabilities(Capabilities::new().read_roots([PathBuf::from("/tmp/p")])),
    );
    let runtime = ShellRuntime::new_isolated().expect("runtime");

    context.update(|window, cx| {
        assert!(
            !crate::runtime::scope::policy()
                .capabilities()
                .has_read_access(),
            "the default grants nothing"
        );

        // No view: the case a plugin's module top level runs in.
        let (guard, _) = crate::runtime::scope::enter_with_runtime(
            &runtime,
            window,
            cx,
            crate::runtime::scope::ScopePhase::Task,
            None,
            plugin.clone(),
        );
        assert!(
            crate::runtime::scope::policy()
                .capabilities()
                .has_read_access(),
            "inside the scope the plugin's grant is what fs sees"
        );
        drop(guard);

        assert!(
            !crate::runtime::scope::policy()
                .capabilities()
                .has_read_access(),
            "and it does not outlive the call"
        );
    });
}

/// Two policies hold two grants at the same time.
///
/// The point the single process-wide slot could not reach: authority belongs to
/// the code that is running, not to the moment it runs in.
#[gpui::test]
fn two_policies_hold_two_grants_at_once(cx: &mut TestAppContext) {
    cx.update(crate::init);

    let reader = Rc::new(
        Policy::default()
            .with_capabilities(Capabilities::new().read_roots([PathBuf::from("/tmp/reader")])),
    );
    let writer = Rc::new(
        Policy::default()
            .with_capabilities(Capabilities::new().write_roots([PathBuf::from("/tmp/writer")])),
    );

    assert!(reader.capabilities().has_read_access());
    assert!(!reader.capabilities().has_write_access());
    assert!(writer.capabilities().has_write_access());
    assert!(!writer.capabilities().has_read_access());

    // Both are alive at the same instant, and neither is the other.
    assert!(!Rc::ptr_eq(&reader, &writer));
}
