use crate::host::modules::{ExportKind, HostModules};
use std::fmt::Write as _;

pub(super) fn declarations(registry: &HostModules) -> String {
    let mut out = String::new();
    for module in registry.iter() {
        let name = module.name();
        let _ = writeln!(out, "\ndeclare module \"{name}\" {{");
        match module.declared() {
            Some(declarations) => out.push_str(&reindented(declarations)),
            None => {
                out.push_str("  import { NativeElement, HostValue } from \"gpui-kit\";\n\n");
                for (export, kind) in module.exports() {
                    let _ = match kind {
                        ExportKind::Component => writeln!(
                            out,
                            "  export const {export}: {{ new(id: string, props: HostValue): NativeElement }};"
                        ),
                        ExportKind::Function | ExportKind::Async => {
                            let returns = if kind == ExportKind::Async {
                                "Promise<HostValue>"
                            } else {
                                "HostValue"
                            };
                            writeln!(
                                out,
                                "  export function {export}(...args: HostValue[]): {returns};"
                            )
                        }
                    };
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
