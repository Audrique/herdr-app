use super::*;

#[gpui::test]
fn external_file_drops_reach_mod_elements(cx: &mut TestAppContext) {
    use gpui::{ExternalPaths, FileDropEvent, InputEvent};
    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { note } from "fixture";
export default class extends View {
  render() {
    return div().size_full().on_drop((event, cx) => { note(event.paths); cx.stop_propagation(); });
  }
}"#,
    );
    let paths = Rc::new(RefCell::new(Vec::new()));
    let calls = paths.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_host_module(HostModule::new("fixture").function("note", move |a| {
                calls.borrow_mut().push(from_host(a.value(0)?));
                Ok(HostValue::Null)
            }))
            .unwrap(),
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window =
        cx.add_window(|window, cx| Mounted(runtime.try_load(fixture.path(), window, cx).unwrap()));
    let mut visual = VisualTestContext::from_window(*window.deref(), cx);
    visual.update(|window, cx| window.draw(cx).clear(cx));
    visual.run_until_parked();
    visual.update(|window, cx| {
        let position = gpui::point(gpui::px(20.), gpui::px(20.));
        // Typed last, as before dragging a screenshot in: no mouse move reaches the window.
        window.dispatch_event(
            gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse("a").unwrap(),
                is_held: false,
                prefer_character_input: false,
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            FileDropEvent::Entered {
                position,
                paths: ExternalPaths(
                    [
                        PathBuf::from("/var/tmp/screenshot.png"),
                        PathBuf::from("/var/tmp/a file.jpg"),
                    ]
                    .into_iter()
                    .collect(),
                ),
            }
            .to_platform_input(),
            cx,
        );
        window.draw(cx).clear(cx);
        window.dispatch_event(FileDropEvent::Submit { position }.to_platform_input(), cx);
    });
    visual.run_until_parked();
    assert_eq!(
        *paths.borrow(),
        vec![json!(["/var/tmp/screenshot.png", "/var/tmp/a file.jpg"])]
    );
}

struct PathDropTarget {
    root: gpui::Entity<ShellRoot>,
    drops: Rc<RefCell<Vec<herdr_shell::DraggedPaths>>>,
}
impl Render for PathDropTarget {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        use gpui::{InteractiveElement, ParentElement, Styled};
        let drops = self.drops.clone();
        gpui::div()
            .w(gpui::px(400.))
            .h(gpui::px(300.))
            .on_drop(move |paths: &herdr_shell::DraggedPaths, _, _| {
                drops.borrow_mut().push(paths.clone())
            })
            .child(self.root.clone())
    }
}

fn assert_path_drag_preview_at(visual: &mut VisualTestContext, cursor: gpui::Point<gpui::Pixels>) {
    visual.update(|window, cx| {
        assert!(cx.has_active_drag());
        window.draw(cx).clear(cx);
        let scale = window.scale_factor();
        let mut badges: Vec<_> = window
            .painted_quads()
            .into_iter()
            .filter(|quad| {
                quad.corner_radii.top_left == gpui::px(6.).scale(scale)
                    && quad.border_widths.top == gpui::px(1.).scale(scale)
            })
            .map(|quad| quad.bounds)
            .collect();
        // Border sides may be separate quads with the same badge bounds.
        badges.dedup();
        assert_eq!(badges.len(), 1, "one compact file drag badge is painted");
        assert_eq!(
            badges[0].origin,
            (cursor + gpui::point(gpui::px(12.), gpui::px(12.))).scale(scale),
            "the compact badge follows the pointer, not the source element's grab offset"
        );
    });
}

#[gpui::test]
fn file_drag_preview_follows_the_pointer_from_either_end_of_wide_sources(cx: &mut TestAppContext) {
    use gpui::{MouseButton, point, px};
    cx.update(herdr_shell::init);
    for width in [180., 800.] {
        let fixture = script_fixture(&format!(
            r#"
import {{ View, div }} from "gpui-kit";
export default class extends View {{
  render() {{
    return div().id("source").w({width}).h(42).text_right()
      .drag_paths(["/work/notes.txt"]).child("notes.txt");
  }}
}}"#
        ));
        let runtime = ShellRuntime::new_isolated().unwrap();
        let window = cx.add_window(|window, cx| {
            Mounted(runtime.try_load(fixture.path(), window, cx).unwrap())
        });
        let mut visual = VisualTestContext::from_window(*window.deref(), cx);
        visual.simulate_resize(gpui::size(px(1000.), px(600.)));
        visual.update(|window, cx| window.draw(cx).clear(cx));
        visual.run_until_parked();
        for scale in [1., 2.] {
            visual.simulate_scale_factor_change(scale);
            for x in [20., width - 20.] {
                visual.simulate_mouse_down(
                    point(px(x), px(20.)),
                    MouseButton::Left,
                    Default::default(),
                );
                let start = point(px(x + 10.), px(25.));
                visual.simulate_mouse_move(start, MouseButton::Left, Default::default());
                assert_path_drag_preview_at(&mut visual, start);
                for cursor in [point(px(350.), px(150.)), point(px(80.), px(200.))] {
                    visual.simulate_mouse_move(cursor, MouseButton::Left, Default::default());
                    assert_path_drag_preview_at(&mut visual, cursor);
                }
                visual.update(|window, cx| assert!(cx.stop_active_drag(window)));
                visual.simulate_mouse_up(
                    point(px(80.), px(200.)),
                    MouseButton::Left,
                    Default::default(),
                );
                visual.update(|window, cx| window.draw(cx).clear(cx));
            }
        }
    }
}

#[gpui::test]
fn file_tree_native_drags_keep_origin_and_do_not_click_on_drop_or_cancel(cx: &mut TestAppContext) {
    use gpui::{MouseButton, point, px};
    cx.update(herdr_shell::init);
    let clicks = Rc::new(Cell::new(0));
    let calls = clicks.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_host_module(HostModule::new("fixture").function("clicked", move |_| {
                calls.set(calls.get() + 1);
                Ok(HostValue::Null)
            }))
            .unwrap(),
    );
    let script = r#"
import { View, div } from "gpui-kit";
import { clicked } from "fixture";
export default class extends View {
  render() {
    const paths = ["/work/中文 O'Brien/file name.txt", "/work/a folder"];
    const row = div().id("source").w(180).h(80)
      .drag_paths(paths, {on: "server"}).on_click(() => clicked());
    paths[0] = "/changed/after/render";
    return row;
  }
}"#;
    for source in [None, Some("server")] {
        let fixture = script_fixture(&script.replace(
            "on: \"server\"",
            if source.is_some() {
                "on: \"server\""
            } else {
                "on: null"
            },
        ));
        let runtime = ShellRuntime::new_isolated().unwrap();
        let drops = Rc::new(RefCell::new(Vec::new()));
        let observed = drops.clone();
        let window = cx.add_window(|window, cx| PathDropTarget {
            root: runtime.try_load(fixture.path(), window, cx).unwrap(),
            drops: observed,
        });
        let mut visual = VisualTestContext::from_window(*window.deref(), cx);
        visual.update(|window, cx| window.draw(cx).clear(cx));
        visual.run_until_parked();
        let before = clicks.get();
        visual.simulate_click(point(px(20.), px(20.)), Default::default());
        assert_eq!(
            clicks.get(),
            before + 1,
            "a normal click still opens the row"
        );
        for attempt in 0..3 {
            visual.simulate_mouse_down(
                point(px(20.), px(20.)),
                MouseButton::Left,
                Default::default(),
            );
            visual.simulate_mouse_move(
                point(px(35.), px(35.)),
                MouseButton::Left,
                Default::default(),
            );
            assert_path_drag_preview_at(&mut visual, point(px(35.), px(35.)));
            if attempt == 2 {
                visual.update(|window, cx| assert!(cx.stop_active_drag(window)));
            }
            let end = if attempt == 1 {
                point(px(500.), px(400.))
            } else {
                point(px(250.), px(150.))
            };
            visual.simulate_mouse_move(end, MouseButton::Left, Default::default());
            visual.simulate_mouse_up(end, MouseButton::Left, Default::default());
            visual.run_until_parked();
            visual.update(|_, cx| assert!(!cx.has_active_drag()));
        }
        assert_eq!(
            clicks.get(),
            before + 1,
            "dragging never previews or expands the row"
        );
        assert_eq!(
            *drops.borrow(),
            vec![herdr_shell::DraggedPaths {
                paths: vec![
                    "/work/中文 O'Brien/file name.txt".into(),
                    "/work/a folder".into()
                ],
                on: source.map(str::to_owned),
            }],
            "only the completed drop delivers the original snapshot"
        );
    }
}

#[gpui::test]
fn file_drags_from_other_apps_report_the_held_button(cx: &mut TestAppContext) {
    use gpui::{ExternalPaths, FileDropEvent, InputEvent};
    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { note } from "fixture";
export default class extends View {
  render() {
    return div().id("row").size_full().on_mouse_move((e) => note(e.pressed_button ?? "none"));
  }
}"#,
    );
    let log = Rc::new(RefCell::new(Vec::new()));
    let calls = log.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_host_module(HostModule::new("fixture").function("note", move |a| {
                calls.borrow_mut().push(from_host(a.value(0)?));
                Ok(HostValue::Null)
            }))
            .unwrap(),
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window =
        cx.add_window(|window, cx| Mounted(runtime.try_load(fixture.path(), window, cx).unwrap()));
    let mut visual = VisualTestContext::from_window(*window.deref(), cx);
    visual.update(|window, cx| window.draw(cx).clear(cx));
    visual.run_until_parked();
    visual.update(|window, cx| {
        window.dispatch_event(
            FileDropEvent::Entered {
                position: gpui::point(gpui::px(20.), gpui::px(20.)),
                paths: ExternalPaths([PathBuf::from("/var/tmp/notes.md")].into_iter().collect()),
            }
            .to_platform_input(),
            cx,
        );
        window.draw(cx).clear(cx);
        window.dispatch_event(
            FileDropEvent::Pending {
                position: gpui::point(gpui::px(30.), gpui::px(25.)),
            }
            .to_platform_input(),
            cx,
        );
        window.draw(cx).clear(cx);
        window.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx);
    });
    visual.run_until_parked();
    let seen = log.borrow().clone();
    assert!(
        !seen.is_empty(),
        "the drag's moves should reach the element"
    );
    assert!(
        seen.iter().all(|b| *b == json!("left")),
        "every move of a file drag should carry the held button: {seen:?}"
    );
}

#[gpui::test]
fn window_mouse_events_follow_a_drag_off_the_element(cx: &mut TestAppContext) {
    use gpui::{
        DispatchPhase, Modifiers, MouseButton, MouseMoveEvent, MouseUpEvent, NavigationDirection,
        ParentElement as _, Styled as _, point, px,
    };

    struct MountedWithCapture(gpui::Entity<ShellRoot>);

    impl Render for MountedWithCapture {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            gpui::div()
                .size_full()
                // Like terminal selection, these listeners can stop events in capture.
                // Register before the mod so an ordinary capture listener there would miss them.
                .child(
                    gpui::canvas(
                        |_, _, _| {},
                        |_, _, window, _| {
                            window.on_mouse_event(|e: &MouseMoveEvent, phase, _, cx| {
                                if phase == DispatchPhase::Capture && e.position.y >= px(30.) {
                                    cx.stop_propagation();
                                }
                            });
                            window.on_mouse_event(|e: &MouseUpEvent, phase, _, cx| {
                                if phase == DispatchPhase::Capture && e.position.y >= px(30.) {
                                    cx.stop_propagation();
                                }
                            });
                        },
                    )
                    .absolute(),
                )
                .child(self.0.clone())
        }
    }

    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { v_flex } from "gpui-base";
import { note } from "fixture";
export default class extends View {
  render() {
    const bar = div().id("bar").w(100).h(30).border(3).p(5).flex_none()
      .on_mouse_down("left", () => { this.dragging = true; })
      .on_mouse_up("left", () => { this.dragging = false; note("bar-up"); });
    return v_flex().size_full().pl(40)
      .child(this.done ? bar : bar
        .on_window_mouse_move((e) => {
          note(`move ${e.local_position.x},${e.local_position.y} ${e.pressed_button ?? "none"}`);
          if (this.dragging && e.pressed_button !== "left") {
            this.dragging = false;
            note("cancelled");
          }
        })
        .on_window_mouse_up("left", (e, cx) => {
          note(`up ${e.button} ${e.local_position.x},${e.local_position.y} ${e.bounds.width}x${e.bounds.height}`);
          if (e.local_position.y < 30) {
            cx.stop_propagation();
          } else {
            this.done = true;
            cx.propagate();
            cx.notify();
          }
        })
        .on_window_mouse_up("back", (e) => note(`up ${e.button}`))
        .on_window_mouse_up("forward", (e) => note(`up ${e.button}`)))
      .child(div().id("pane").flex_1().on_mouse_up("left", () => note("pane-up")));
  }
}"#,
    );
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let calls = log.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_host_module(HostModule::new("fixture").function("note", move |a| {
                calls.borrow_mut().push(a.string(0)?.to_owned());
                Ok(HostValue::Null)
            }))
            .unwrap(),
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|window, cx| {
        MountedWithCapture(runtime.try_load(fixture.path(), window, cx).unwrap())
    });
    let mut visual = VisualTestContext::from_window(*window.deref(), cx);
    visual.simulate_resize(gpui::size(px(400.), px(400.)));
    let draw = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| window.draw(cx).clear(cx));
        visual.run_until_parked();
    };
    draw(&mut visual);

    let none = Modifiers::default();
    let over_bar = point(px(60.), px(20.));
    let over_pane = point(px(90.), px(300.));

    visual.simulate_mouse_down(over_bar, MouseButton::Left, none);
    visual.simulate_mouse_up(over_bar, MouseButton::Left, none);
    visual.simulate_mouse_down(over_bar, MouseButton::Left, none);
    visual.simulate_mouse_move(over_pane, MouseButton::Left, none);
    // A release outside the window can leave the next move as the only signal.
    visual.simulate_mouse_move(over_pane, None, none);
    visual.simulate_mouse_down(over_bar, MouseButton::Left, none);
    visual.simulate_mouse_up(over_pane, MouseButton::Right, none);
    visual.simulate_mouse_up(
        over_pane,
        MouseButton::Navigate(NavigationDirection::Back),
        none,
    );
    visual.simulate_mouse_up(
        over_pane,
        MouseButton::Navigate(NavigationDirection::Forward),
        none,
    );
    visual.simulate_mouse_up(over_pane, MouseButton::Left, none);
    draw(&mut visual);
    visual.simulate_mouse_move(over_bar, None, none);
    visual.simulate_mouse_up(over_pane, MouseButton::Left, none);
    draw(&mut visual);

    assert_eq!(
        *log.borrow(),
        [
            "up left 20,20 100x30",
            "bar-up",
            "move 50,300 left",
            "move 50,300 none",
            "cancelled",
            "up back",
            "up forward",
            "up left 50,300 100x30",
        ]
    );
}
