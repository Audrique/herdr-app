use crate::quickjs::ShellRuntime;
use crate::quickjs::execution::jit::shell_jit_config;

#[test]
fn nested_suspension_preserves_the_outer_state() {
    let runtime = ShellRuntime::new_isolated_jit().unwrap();

    runtime
        .with_jit_suspended(|| {
            assert!(runtime.js_runtime.jit().is_suspended());
            runtime.with_jit_suspended(|| Ok(()))?;
            assert!(runtime.js_runtime.jit().is_suspended());
            Ok(())
        })
        .unwrap();

    assert!(!runtime.js_runtime.jit().is_suspended());
}

#[cfg(debug_assertions)]
#[test]
fn debug_runtimes_stay_on_the_interpreter_tier() {
    let config = shell_jit_config().expect("JIT configuration");
    assert_eq!(config.call_threshold(), u32::MAX);
    assert_eq!(config.loop_threshold(), u32::MAX);
}
