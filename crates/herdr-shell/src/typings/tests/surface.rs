use super::base_declarations;

pub(super) fn element_methods(declarations: &str) -> Vec<String> {
    declarations
        .lines()
        .skip_while(|line| !line.starts_with("  export interface NativeElement {"))
        .skip(1)
        .take_while(|line| !line.starts_with("  }"))
        .filter_map(|line| {
            let line = line.trim_start();
            let name = line.split(['(', '<']).next()?;
            (!name.is_empty()
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && line.len() > name.len())
            .then(|| name.to_owned())
        })
        .collect()
}

#[test]
fn shared_types_are_declared_by_the_layer_that_owns_them() {
    let declarations = base_declarations();
    let module = |specifier: &str| {
        let start = declarations
            .find(&format!("declare module \"{specifier}\" {{"))
            .unwrap_or_else(|| panic!("missing module {specifier}"));
        let end = start
            + declarations[start..]
                .find("\n}\n")
                .expect("unterminated module");
        &declarations[start..end]
    };
    let gpui = module("gpui-kit");
    let base = module("gpui-base");
    let shell = module("gpui-shell");

    assert!(base.contains("export type ColorToken"));
    assert!(!gpui.contains("export type ColorToken"));
    for name in [
        "LengthString",
        "PathCoordinate",
        "Props",
        "ElementBounds",
        "ScopePhase",
        "MotionProperty",
        "DialogOptions",
        "ToastOptions",
        "TaskOptions",
    ] {
        assert!(
            shell.contains(&format!("export type {name}"))
                || shell.contains(&format!("export interface {name}")),
            "{name} is not owned by gpui-shell"
        );
        assert!(
            !gpui.contains(&format!("export type {name}"))
                && !gpui.contains(&format!("export interface {name}")),
            "{name} leaked into gpui"
        );
    }
    for name in ["View", "Entity", "Context", "AsyncContext", "Task"] {
        assert!(
            gpui.contains(&format!("export abstract class {name}"))
                || gpui.contains(&format!("export interface {name}")),
            "{name} must stay in gpui"
        );
    }
    assert!(base.contains("export interface PartType"));
    assert!(!gpui.contains("export interface PartType"));
    assert!(base.contains("export interface ComponentType"));
    assert!(!gpui.contains("export interface ComponentType"));
    assert!(base.contains("export type Placement"));
    assert!(!declarations.contains("SheetSide"));
    assert!(gpui.contains("export type Axis"));
    assert!(!declarations.contains("GroupAxis"));
    assert!(gpui.contains("export interface PathBuilder"));
    assert!(!shell.contains("export interface PathBuilder"));
}

#[test]
fn no_internal_name_leaks_into_the_surface() {
    let declarations = base_declarations();
    for internal in ["__id", "__apply", "__state", "__gpui", "__styleNames"] {
        assert!(
            !declarations.contains(internal),
            "`{internal}` is engine plumbing and must not be declared"
        );
    }
    assert!(!declarations.contains("__"));
}

#[test]
fn compatibility_is_manifest_metadata_not_a_script_api() {
    let declarations = base_declarations();
    assert!(!declarations.contains("require_api"));
    assert!(declarations.contains(&format!(
        "for gpui-shell {}.",
        crate::application::manifest::SHELL_VERSION
    )));
}

#[test]
fn the_output_is_structurally_balanced() {
    let declarations = base_declarations();
    let opened = declarations.matches('{').count();
    let closed = declarations.matches('}').count();
    assert_eq!(opened, closed, "unbalanced braces");

    for method in element_methods(&declarations) {
        assert!(!method.is_empty(), "a method line has no name");
    }
    assert!(declarations.contains("declare module \"gpui-kit\" {"));
    assert!(declarations.contains("declare module \"gpui\" {\n  export * from \"gpui-kit\";\n}"));
    // The global declaration follows the module blocks, and has to stay
    // outside it: a `declare module` body cannot introduce a global, and
    // this file is only in script mode because it has no top-level import
    // or export of its own.
    assert!(declarations.contains("\ninterface Window extends GpuiShellWindow {}"));
    assert!(declarations.contains("\ndeclare var window: Window & typeof globalThis;"));
    assert!(declarations.ends_with(";\n"));
}

#[test]
fn public_types_name_script_concepts_not_declaration_scaffolding() {
    let declarations = base_declarations();

    for name in [
        "PathBuilderHandle",
        "BackgroundValue",
        "VirtualListScrollHandleType",
        "InputStateHandle",
        "InputStateType",
        "InputType",
        "NumberInputType",
        "TextareaStateHandle",
        "TextareaStateType",
        "TextareaType",
        "SliderStateHandle",
        "SliderStateType",
        "SliderPartType",
        "OtpStateHandle",
        "OtpStateType",
        "OtpInputType",
        "PopupType",
        "DatePickerType",
        "ScrollbarType",
    ] {
        assert!(
            !declarations.contains(&format!("export interface {name}")),
            "declaration-only carrier `{name}` leaked into the public interface"
        );
    }

    for name in [
        "PathBuilder",
        "Background",
        "VirtualListScrollHandle",
        "InputState",
        "TextareaState",
        "SliderState",
        "OtpState",
    ] {
        assert!(
            declarations.contains(&format!("export interface {name}")),
            "the instance type `{name}` is not directly nameable"
        );
    }
}
