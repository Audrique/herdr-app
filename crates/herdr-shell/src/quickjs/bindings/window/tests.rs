use crate::{
    ShellRuntime,
    runtime::scope::{self, ScopePhase},
    tests::window::shell_root,
    view::{ScriptView, root::ShellRoot},
};
use gpui::{Entity, TestAppContext, VisualTestContext, WindowAppearance};
use rquickjs::FromJs;
use std::rc::Rc;

fn shell(cx: &mut TestAppContext) -> (Rc<ShellRuntime>, Entity<ShellRoot>, &mut VisualTestContext) {
    let (root, cx) = shell_root(cx);
    (ShellRuntime::new().unwrap(), root, cx)
}

fn eval<T: for<'js> FromJs<'js> + 'static>(
    runtime: &Rc<ShellRuntime>,
    cx: &mut VisualTestContext,
    phase: ScopePhase,
    source: &str,
) -> anyhow::Result<T> {
    cx.update(|window, app| {
        let (_guard, _) =
            scope::enter_with_runtime(runtime, window, app, phase, None, scope::policy());
        runtime.with_js(|ctx| ctx.eval::<T, _>(source))
    })
}

#[test]
fn every_platform_appearance_reduces_to_light_or_dark() {
    use WindowAppearance::{Dark, Light, VibrantDark, VibrantLight};
    for (appearance, name) in [
        (Light, "light"),
        (Dark, "dark"),
        (VibrantLight, "light"),
        (VibrantDark, "dark"),
    ] {
        assert_eq!(super::appearance_name(appearance), name);
    }
}

#[gpui::test]
fn the_window_reports_dialog_depth_and_runs_builders_only_at_draw_time(cx: &mut TestAppContext) {
    let (runtime, root, cx) = shell(cx);
    let result:String = eval(&runtime,cx,ScopePhase::Event,r#"
        const name = "notes.md";
        const first = window.open_dialog(() => { globalThis.__seen = name; return __gpui.text(name); });
        const second = window.open_dialog(() => __gpui.text("detail"), {escape_dismissable:false});
        JSON.stringify([first,second,window.close_dialog(),globalThis.__seen ?? ""])
    "#).unwrap();
    assert_eq!(result, r#"[1,2,true,""]"#);
    assert_eq!(root.read_with(cx, |root, _| root.dialog_count()), 1);
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let seen: String = eval(
        &runtime,
        cx,
        ScopePhase::Render,
        "window.has_active_dialog() && globalThis.__seen",
    )
    .unwrap();
    assert_eq!(seen, "notes.md");
    let cleared: bool = eval(
        &runtime,
        cx,
        ScopePhase::Event,
        "window.close_all_dialogs() === 1 && !window.close_dialog()",
    )
    .unwrap();
    assert!(cleared);
}

#[gpui::test]
fn each_overlay_keeps_only_its_calling_runtime_alive(cx: &mut TestAppContext) {
    let (owner, root, cx) = shell(cx);
    let isolated = ShellRuntime::new().expect("second runtime");
    let weak = Rc::downgrade(&isolated);
    eval::<u32>(
        &isolated,
        cx,
        ScopePhase::Event,
        "window.open_dialog(() => __gpui.text('isolated'))",
    )
    .expect("open dialog from isolated runtime");

    let mounted_runtime = root.read_with(cx, |root, cx| {
        let view = root
            .topmost_dialog()
            .expect("dialog")
            .clone()
            .downcast::<ScriptView>()
            .expect("script dialog");
        view.read(cx).runtime()
    });
    assert!(Rc::ptr_eq(&mounted_runtime, &isolated));
    drop(mounted_runtime);
    drop(isolated);
    assert!(
        weak.upgrade().is_some(),
        "the dialog still owns its runtime"
    );

    eval::<bool>(&owner, cx, ScopePhase::Event, "window.close_dialog()").unwrap();
    cx.run_until_parked();
    assert!(
        weak.upgrade().is_none(),
        "closing must release the dialog runtime"
    );
}

#[gpui::test]
fn toast_receipts_match_the_installed_window_contract(cx: &mut TestAppContext) {
    let (runtime, root, cx) = shell(cx);
    let receipt = eval::<String>(
        &runtime,
        cx,
        ScopePhase::Event,
        r#"
      const pinned = window.push_toast({ title: "Saved", description: "3 files",
          level: "success", timeout: null, id: "shell-toast-1" });
      const generated = window.push_toast({ title: "Indexed" });
      JSON.stringify([pinned, typeof generated, generated !== pinned,
          window.remove_toast(generated), window.clear_toasts(), window.clear_toasts()])
    "#,
    )
    .unwrap();
    assert_eq!(receipt, r#"["shell-toast-1","string",true,true,1,0]"#);
    assert_eq!(root.read_with(cx, |root, _| root.toast_count()), 2);
}

#[gpui::test]
fn a_script_puts_the_performance_hud_on_the_root_and_takes_it_down(cx: &mut TestAppContext) {
    let (runtime, root, cx) = shell(cx);
    assert!(!root.read_with(cx, |root, _| root.fps_monitor_visible()));

    eval::<()>(
        &runtime,
        cx,
        ScopePhase::Event,
        r#"__show_fps_monitor({ anchor: "bottom_left", frame_budget: 8.33 })"#,
    )
    .expect("show");
    assert!(root.read_with(cx, |root, _| root.fps_monitor_visible()));
    let visible: bool =
        eval(&runtime, cx, ScopePhase::Event, "__fps_monitor_visible()").expect("visible");
    assert!(visible);

    // Up means drawn: the root's own layer carries the HUD, not the script's tree.
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let hidden: bool = eval(&runtime, cx, ScopePhase::Event, "__hide_fps_monitor()").expect("hide");
    assert!(hidden);
    assert!(!root.read_with(cx, |root, _| root.fps_monitor_visible()));
    let hidden_again: bool =
        eval(&runtime, cx, ScopePhase::Event, "__hide_fps_monitor()").expect("hide again");
    assert!(!hidden_again, "nothing was up to take down");
}

#[gpui::test]
fn invalid_options_name_the_offending_field_and_leave_the_root_alone(cx: &mut TestAppContext) {
    let (runtime, root, cx) = shell(cx);
    for (call, field, expected) in [
        (
            r#"window.open_sheet_at("middle", () => __gpui.text("filters"))"#,
            "middle",
            "left, right, top or bottom",
        ),
        (
            r#"window.push_toast({title:"Gone",level:"fatal"})"#,
            "fatal",
            "info, success, warning or error",
        ),
        (
            r#"__show_fps_monitor({anchor:"middle"})"#,
            "middle",
            "bottom_left",
        ),
        (
            "__show_fps_monitor({ frame_budget: 1e100 })",
            "frame_budget",
            "duration",
        ),
        (
            "window.open_dialog(() => __gpui.text('x'), { escapeDismissable:false })",
            "escapeDismissable",
            "escape_dismissable",
        ),
    ] {
        let message = eval::<()>(&runtime, cx, ScopePhase::Event, call)
            .unwrap_err()
            .to_string();
        assert!(
            message.contains(field) && message.contains(expected),
            "{call}: {message}"
        );
    }
    root.read_with(cx, |root, _| {
        assert!(root.sheet().is_none());
        assert_eq!(root.dialog_count(), 0);
        assert_eq!(root.toast_count(), 0);
        assert!(!root.fps_monitor_visible());
    });
}

#[gpui::test]
fn reads_during_render_are_allowed_but_changes_need_an_event_or_task(cx: &mut TestAppContext) {
    let (runtime, root, cx) = shell(cx);
    eval::<()>(
        &runtime,
        cx,
        ScopePhase::Task,
        "window.open_sheet(() => __gpui.text('filters'))",
    )
    .unwrap();
    for call in [
        "window.close_sheet()",
        "window.open_dialog(() => __gpui.text('x'))",
        "window.clear_toasts()",
        "window.refresh()",
    ] {
        let message = eval::<()>(&runtime, cx, ScopePhase::Render, call)
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("`render` phase") && message.contains("event"),
            "{message}"
        );
    }
    assert!(
        eval::<bool>(
            &runtime,
            cx,
            ScopePhase::Render,
            "window.has_active_sheet() && !window.has_active_dialog()"
        )
        .unwrap()
    );
    assert!(root.read_with(cx, |root, _| root.sheet().is_some()));
}
