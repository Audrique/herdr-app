use crate::{
    Capabilities, Policy,
    runtime::scope::{self, ScopePhase},
    tests::window::{blank_window, isolated_runtime},
};
use gpui::TestAppContext;
use std::rc::Rc;

#[gpui::test]
fn nested_calls_restore_the_callers_grants_even_before_a_view_exists(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let mut context = blank_window(cx);
    let root = crate::tests::TempTree::new("nested-permissions");
    let reader =
        Policy::new().with_capabilities(Capabilities::new().read_roots([root.path().to_owned()]));
    let writer =
        Policy::new().with_capabilities(Capabilities::new().write_roots([root.path().to_owned()]));
    context.update(|window, cx| {
        let grants = || {
            let policy = scope::policy();
            (
                policy.capabilities().has_read_access(),
                policy.capabilities().has_write_access(),
            )
        };
        assert_eq!(grants(), (false, false));
        let (outer, _) = scope::enter_with_runtime(
            &runtime,
            window,
            cx,
            ScopePhase::Task,
            None,
            Rc::new(reader),
        );
        assert_eq!(grants(), (true, false));
        let (inner, _) = scope::enter_with_runtime(
            &runtime,
            window,
            cx,
            ScopePhase::Task,
            None,
            Rc::new(writer),
        );
        assert_eq!(grants(), (false, true));
        drop(inner);
        assert_eq!(grants(), (true, false));
        drop(outer);
        assert_eq!(grants(), (false, false));
    });
}
