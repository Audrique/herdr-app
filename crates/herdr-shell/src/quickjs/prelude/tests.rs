use super::checked_methods;
use crate::quickjs::ShellRuntime;
use rquickjs::Function;

#[test]
fn checked_methods_dispatch_every_declared_value_and_reject_unknown_values() {
    let runtime = ShellRuntime::new().unwrap();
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
        for (name, values) in checked_methods() {
            for value in values {
                let result: String = probe.call((name, value))?;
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
    let runtime = ShellRuntime::new().unwrap();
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

#[test]
fn the_shared_prototype_matches_the_declared_native_and_text_view_methods() {
    let runtime = ShellRuntime::new().unwrap();
    let installed: String = runtime
        .with_js(|ctx| {
            ctx.eval(
                r#"
        Object.getOwnPropertyNames(Object.getPrototypeOf(__gpui.__element(1)))
          .sort().join("\n")
    "#,
            )
        })
        .unwrap();

    let api = crate::type_declarations(&crate::Policy::new());
    let mut declared = Vec::new();
    for interface in ["NativeElement", "TextViewElement extends NativeElement"] {
        let start = format!("  export interface {interface} {{");
        declared.extend(
            api.lines()
                .skip_while(|line| *line != start)
                .skip(1)
                .take_while(|line| !line.starts_with("  }"))
                .filter_map(|line| {
                    let (name, _) = line.trim_start().split_once(['(', '<'])?;
                    name.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_')
                        .then_some(name)
                }),
        );
    }
    declared.sort_unstable();
    assert_eq!(declared, installed.lines().collect::<Vec<_>>());
}
