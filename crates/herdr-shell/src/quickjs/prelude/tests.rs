use crate::{components::registry::ELEMENT_METHOD_VALUES, quickjs::ShellRuntime};
use rquickjs::Function;

#[test]
fn declarations_withhold_the_behaviors_the_engine_gates() {
    assert_eq!(
        crate::components::registry::REGISTERED_COMMON_BEHAVIORS,
        ["disabled", "selected", "on_click"]
    );
}

#[test]
fn checked_methods_dispatch_every_declared_value_and_reject_unknown_values() {
    let runtime = ShellRuntime::new_isolated().unwrap();
    runtime.with_js(|ctx| {
        let probe: Function = ctx.eval(r#"
            (name, value) => {
                const element = __gpui.__element(42);
                let calls = 0;
                const apply = globalThis.__apply;
                globalThis.__apply = (id, method, args) => {
                    if (id !== 42 || method !== name || args.length !== 1 || args[0] !== value) {
                        throw new Error("incorrect element dispatch");
                    }
                    calls++;
                };
                try {
                    const result = element[name](value);
                    return result === element && calls === 1 ? "accepted" : "incorrect";
                } catch (error) {
                    if (!(error instanceof TypeError) || calls !== 0 || !error.message.includes(name)) throw error;
                    return "rejected";
                } finally {
                    globalThis.__apply = apply;
                }
            }
        "#)?;
        for &(name, values) in ELEMENT_METHOD_VALUES {
            for value in values {
                let result: String = probe.call((name, *value))?;
                assert_eq!(result, "accepted", "{name}({value})");
            }
            let result: String = probe.call((name, "unknown"))?;
            assert_eq!(result, "rejected", "{name}(unknown)");
        }
        Ok(())
    }).unwrap();
}

#[test]
fn setup_tables_are_private_to_the_installed_methods() {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let exposed: Vec<String> = runtime
        .with_js(|ctx| {
            ctx.eval(
                r#"[
            "__nullaryStyles", "__nullaryStyleIndexes", "__paramStyles",
            "__behaviorNames", "__anchorNames", "checkedMethods"
        ].filter((name) => name in globalThis)"#,
            )
        })
        .unwrap();
    assert!(exposed.is_empty(), "leaked startup tables: {exposed:?}");
}
