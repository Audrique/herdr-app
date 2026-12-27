use super::base_declarations;
use gpui::IntoElement as _;

/// The reason HostModule registrations became imports: the declarations can now be
/// generated from the registry instead of hand-written beside the script.
#[test]
fn a_registered_host_module_is_declared_from_the_registry() {
    let policy = crate::Policy::new()
        .with_host_module(
            crate::HostModule::new("market")
                .function("quotes", |_| Ok(crate::HostValue::Null))
                .declarations(
                    "
                export interface Quote {
                  symbol: string;
                }

                export function quotes(): Quote[];
                ",
                ),
        )
        .expect("`market` is not reserved");
    // No TypeScript face, so it gets permissive signatures — which still
    // check the module name and the export name, and still say which
    // exports have to be awaited.
    let policy = policy
        .with_host_module(
            crate::HostModule::new("audit")
                .function("observe", |_| Ok(crate::HostValue::Null))
                .async_function("drain", |_| Ok(async { Ok(crate::HostValue::Null) }))
                .component("AuditPanel", |_, _, _| gpui::div().into_any_element()),
        )
        .expect("`audit` is not reserved");

    let declarations = crate::type_declarations(&policy);
    // The point of the whole change: these names come from the registry,
    // not from a file someone maintains beside the script.
    assert!(
        declarations.contains("declare module \"market\" {"),
        "a registered module must be declared, or its import is untyped"
    );
    assert!(
        declarations.contains("  export function quotes(): Quote[];"),
        "a declared face must be emitted verbatim, not summarised"
    );
    // The indentation the host wrote inside a multi-line type survives; only
    // the raw string's own leading margin is removed.
    assert!(
        declarations.contains("  export interface Quote {\n    symbol: string;\n  }"),
        "a multi-line declaration was flattened:\n{}",
        &declarations[declarations.find("declare module \"market\"").unwrap()..]
    );
    assert!(
        declarations.contains("declare module \"audit\" {"),
        "a module without a face is still declared, or its name goes unchecked"
    );
    // `HostValue` rather than `any`: the boundary is not wider than the
    // Rust type of that name, and the declarations should not claim it is.
    assert!(
        declarations.contains("  import { NativeElement, HostValue } from \"gpui-kit\";"),
        "the permissive signatures below need this import to resolve"
    );
    assert!(declarations.contains("  export function observe(...args: HostValue[]): HostValue;"));
    assert!(
        declarations.contains("  export function drain(...args: HostValue[]): Promise<HostValue>;")
    );
    assert!(declarations.contains(
        "  export const AuditPanel: { new(id: string, props: HostValue): NativeElement };"
    ));

    assert!(
        !base_declarations().contains("declare module \"market\""),
        "declarations are read from the registry at write time, so a \
         withdrawn module must stop being declared"
    );
}

#[test]
fn each_built_in_module_declares_only_what_its_crate_provides() {
    let declarations = base_declarations();
    let module = |specifier: &str| {
        let start = declarations
            .find(&format!("declare module \"{specifier}\" {{"))
            .unwrap_or_else(|| panic!("missing module {specifier}"));
        let end = declarations[start..]
            .find("\n}\n")
            .expect("unterminated module");
        &declarations[start..start + end]
    };

    // A component is declared where it is implemented. Reading a name out
    // of the wrong module is the failure this guards: `Button` under
    // `"gpui-kit"` would say the runtime draws it, and the whole point of the
    // split is that `gpui-base` does.
    let gpui = module("gpui-kit");
    let base = module("gpui-base");
    for name in [
        "export const Button",
        "export function v_flex",
        "export function set_theme",
    ] {
        assert!(base.contains(name), "`{name}` is not declared in gpui-base");
        assert!(!gpui.contains(name), "`{name}` is also declared in gpui");
    }
    for name in ["export function div", "export interface AsyncContext"] {
        assert!(gpui.contains(name), "`{name}` is not declared in gpui");
        assert!(
            !base.contains(name),
            "`{name}` is also declared in gpui-base"
        );
    }
    assert!(module("gpui-fps").contains("export function fps_monitor(): NativeElement;"));

    // The dependency runs upward only: a layer names what it borrows from
    // `"gpui-kit"`, and `"gpui-kit"` imports nothing back.
    assert!(base.contains("} from \"gpui-kit\";"));
    assert!(!gpui.contains("} from \"gpui-base\";"));
}

/// Every name a built-in module exports is declared, in that same module.
///
/// The two lists are written in different places for different reasons —
/// one wires up the JS module, the other describes it — and a name added to
/// one and not the other is invisible until an application reaches for it:
/// either an import that resolves to nothing the editor knows about, or a
/// declaration promising a binding that is not there.
#[test]
fn the_declarations_name_exactly_what_the_runtime_exports() {
    use crate::quickjs::modules::exports;

    let declarations = base_declarations();
    for (specifier, names) in [
        ("gpui-kit", exports::GPUI),
        ("gpui-base", exports::GPUI_BASE),
        ("gpui-shell", exports::GPUI_SHELL),
        ("gpui-fps", exports::GPUI_FPS),
    ] {
        let start = declarations
            .find(&format!("declare module \"{specifier}\" {{"))
            .unwrap_or_else(|| panic!("missing module {specifier}"));
        let end = start
            + declarations[start..]
                .find("\n}\n")
                .expect("unterminated module");
        let body = &declarations[start..end];

        for name in names {
            // `View` is a class and the rest are functions, constants or
            // interfaces, so match the name as a declared word rather than
            // guessing which keyword introduces it.
            assert!(
                body.contains(&format!("export function {name}"))
                    || body.contains(&format!("export const {name}"))
                    || body.contains(&format!("export class {name}"))
                    || body.contains(&format!("export abstract class {name}")),
                "`{name}` is exported from \"{specifier}\" but declared nowhere in it"
            );
        }

        let declared_values = body
            .lines()
            .filter_map(|line| {
                let line = line.trim_start();
                [
                    "export function ",
                    "export const ",
                    "export class ",
                    "export abstract class ",
                ]
                .into_iter()
                .find_map(|prefix| {
                    line.strip_prefix(prefix).map(|rest| {
                        rest.split(['(', ':', ' ', '{'])
                            .next()
                            .expect("an exported value has a name")
                    })
                })
            })
            .collect::<std::collections::BTreeSet<_>>();
        let runtime_values = names
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            declared_values, runtime_values,
            "the values declared by \"{specifier}\" differ from its run-time exports"
        );
    }
}
