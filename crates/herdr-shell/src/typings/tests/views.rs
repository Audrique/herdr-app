use super::base_declarations;
use crate::components::a11y;

/// The focus and accessibility surface is declared, and the role union is
/// generated from the table the runtime parses through rather than typed
/// out beside it.
#[test]
fn focus_and_accessibility_are_declared_from_the_runtime_tables() {
    let declarations = base_declarations();
    for expected in [
        "    role<Self extends Element>(this: Self, name: Role): Self;",
        "    aria_selected<Self extends Element>(this: Self, value: boolean): Self;",
        "    aria_active_descendant<Self extends Element>(this: Self): Self;",
        "    track_focus<Self extends Element>(this: Self, handle: FocusHandle): Self;",
        "    tab_index<Self extends Element>(this: Self, index: number): Self;",
        "    tab_stop<Self extends Element>(this: Self, value: boolean): Self;",
        // `App::focus_handle` in GPUI, so `cx` here — there is no
        // `FocusHandle::new` to mirror.
        "    focus_handle(): FocusHandle;",
    ] {
        assert!(declarations.contains(expected), "missing: {expected}");
    }

    assert!(!declarations.contains("FocusHandleHandle"));
    assert!(!declarations.contains("VirtualListScrollHandleHandle"));

    for name in a11y::role_names() {
        assert!(
            declarations.contains(&format!("    | \"{name}\"\n")),
            "the role union is missing `{name}`"
        );
    }
    assert!(
        !declarations.contains(&format!("| \"{}\"", a11y::FILTERED_ROLE)),
        "a role GPUI filters out of the accessibility tree must not be offerable"
    );
}

#[test]
fn render_accepts_every_runtime_renderable_shape() {
    let declarations = base_declarations();
    assert!(declarations.contains("abstract render(cx: Context): Element | Entity | string;"));
}

#[test]
fn text_view_behaviors_are_not_declared_on_every_element() {
    let declarations = base_declarations();
    let element = declarations
        .split_once("export interface NativeElement")
        .expect("Element declaration")
        .1
        .split_once("\n  }")
        .expect("end of Element declaration")
        .0;
    assert!(!element.contains("on_link_click("));
    assert!(!element.contains("selectable("));
    assert!(!element.contains("scrollable("));
    assert!(!element.contains("raw_html("));
    let text_view = declarations
        .split_once("export interface TextViewElement extends NativeElement")
        .expect("TextViewElement declaration")
        .1
        .split_once("\n  }")
        .expect("end of TextViewElement declaration")
        .0;
    assert!(text_view.contains("raw_html(value?: boolean): this;"));
    assert!(text_view.contains("markdown_images(value?: boolean): this;"));
    assert!(declarations.contains("html(id: string, html: string): TextViewElement;"));
}

#[test]
fn view_lifecycle_declaration_matches_runtime_calls() {
    let declarations = base_declarations();
    assert!(declarations.contains(
        "init?(props: import(\"gpui-shell\").Props | undefined, cx: AsyncContext): void;"
    ));
    assert!(
        declarations.contains("update?(props: import(\"gpui-shell\").Props | undefined): void;")
    );
    assert!(!declarations.contains("cx?: AsyncContext"));
}

#[test]
fn retained_state_event_names_and_payloads_match_the_runtime() {
    let declarations = base_declarations();
    let union = |names: &[&str]| {
        names
            .iter()
            .map(|name| format!("\"{name}\""))
            .collect::<Vec<_>>()
            .join(" | ")
    };
    assert!(declarations.contains(&format!(
        "on(event: {}, handler: (event: InputEvent, cx: Context)",
        union(crate::runtime::entities::InputEventName::NAMES)
    )));
    assert!(declarations.contains(&format!(
        "on(event: {}, handler: (event: OtpEvent, cx: Context)",
        union(crate::runtime::entities::OtpEventName::NAMES)
    )));
    assert!(declarations.contains("export interface InputEvent"));
    assert!(declarations.contains("export interface OtpEvent"));
    assert!(!declarations.contains("handler: (event: any, cx: Context)"));
}

#[test]
fn retained_nested_views_are_declared() {
    let declarations = base_declarations();
    for expected in [
        "  export interface Entity {",
        "    set_props(props?: import(\"gpui-shell\").Props): void;",
        "    release(): boolean;",
    ] {
        assert!(declarations.contains(expected), "missing: {expected}");
    }
}

#[test]
fn targeted_notify_is_declared() {
    assert!(
        base_declarations().contains("    notify(target?: Entity): void;"),
        "Context.notify must expose GPUI's targeted entity notification"
    );
}

#[test]
fn nested_update_rollback_contract_names_its_supported_boundary() {
    let declarations = base_declarations();
    for expected in [
        "post-update descriptors remain legally redefinable or deletable",
        "including callable objects",
        "shell-owned entities, tasks and nested views newly created by the update",
        "JavaScript private fields and internal slots",
        "making an existing configurable property non-configurable",
        "pre-existing native handles explicitly released by update",
    ] {
        assert!(declarations.contains(expected), "missing: {expected}");
    }
    assert!(
        !declarations.contains("a failure rolls back")
            && !declarations
                .contains("ordinary reachable configurable object properties are restored"),
        "the public contract must not promise unconditional rollback"
    );
}

/// The anchor union is generated from the table the runtime parses through,
/// so a corner an editor accepts is one `anchor(...)` accepts.
#[test]
fn the_anchored_surfaces_are_declared_from_the_runtime_anchor_table() {
    let declarations = base_declarations();
    for name in crate::runtime::placement::ANCHOR_NAMES {
        assert!(
            declarations.contains(&format!("    | \"{name}\"\n")),
            "the anchor union is missing `{name}`"
        );
    }
    for expected in [
        "    anchor<Self extends Element>(this: Self, value: Anchor): Self;",
        "    mouse_button<Self extends Element>(this: Self, value: MouseButton): Self;",
        "    trigger<Self extends Element>(this: Self, element: Element): Self;",
        "    open_delay<Self extends Element>(this: Self, ms: number): Self;",
        "    close_delay<Self extends Element>(this: Self, ms: number): Self;",
        "  export const Popover: ComponentType;",
        "  export const HoverCard: ComponentType;",
    ] {
        assert!(declarations.contains(expected), "missing: {expected}");
    }
}

#[test]
fn motion_policies_are_declared_without_per_frame_callbacks() {
    let declarations = base_declarations();
    assert!(declarations.contains(
        "transition<Self extends Element>(this: Self, property: import(\"gpui-shell\").MotionProperty, policy: number | import(\"gpui-shell\").TransitionPolicy): Self;"
    ));
    assert!(
        declarations.contains(
            "spring<Self extends Element>(this: Self, property: import(\"gpui-shell\").MotionProperty, policy?: import(\"gpui-shell\").SpringPolicy): Self;"
        )
    );
    assert!(declarations.contains(
        "type MotionProperty = \"opacity\" | \"width\" | \"height\" | \"left\" | \"top\";"
    ));
    assert!(!declarations.contains("on_animation_frame"));
}
