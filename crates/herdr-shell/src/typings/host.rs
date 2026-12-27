use std::fmt::Write as _;

pub(super) fn declarations() -> String {
    let registry = crate::host::modules::modules();
    let mut out = String::new();
    for name in registry.module_names() {
        let Ok(module) = registry.get(name) else {
            continue;
        };
        let _ = writeln!(out, "\ndeclare module \"{name}\" {{");
        match module.declared() {
            Some(declarations) => out.push_str(&reindented(declarations)),
            None => {
                // `HostValue`, not `any`. The boundary carries exactly what the
                // Rust type of that name carries, so `any` would be wider than
                // the runtime: a script passing a function or a Symbol would
                // type-check and then be refused at the call.
                out.push_str("  import { NativeElement, HostValue } from \"gpui-kit\";\n\n");
                for function in module.function_names() {
                    // Permissive about shape, but not wrong about the one thing
                    // the caller has to get right: an asynchronous export is
                    // awaited.
                    let returns = if module.is_async(function) {
                        "Promise<HostValue>"
                    } else {
                        "HostValue"
                    };
                    let _ = writeln!(
                        out,
                        "  export function {function}(...args: HostValue[]): {returns};"
                    );
                }
                for component in module.component_names() {
                    let _ = writeln!(
                        out,
                        "  export const {component}: {{ new(id: string, props: HostValue): NativeElement }};"
                    );
                }
            }
        }
        out.push_str("}\n");
    }
    out
}

fn reindented(declarations: &str) -> String {
    let common = declarations
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start().len())
        .min()
        .unwrap_or(0);

    let mut out = String::new();
    for line in declarations.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            out.push('\n');
        } else {
            let _ = writeln!(out, "  {}", &line[common..]);
        }
    }
    out
}
