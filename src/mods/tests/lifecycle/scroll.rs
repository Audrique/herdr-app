use super::*;

#[gpui::test]
fn size_change_reports_initial_and_resized_layout_without_pointer_input(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { note } from "fixture";
export default class extends View {
  render() {
    return div().id("root").size_full().border(3).p(7)
      .on_size_change((size, cx) => { note(size.width, size.height); cx.notify(); });
  }
}"#,
    );
    let sizes = Rc::new(RefCell::new(Vec::new()));
    let calls = sizes.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_host_module(HostModule::new("fixture").function("note", move |a| {
                calls.borrow_mut().push((a.number(0)?, a.number(1)?));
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
    assert_eq!(sizes.borrow().len(), 1);
    visual.update(|window, cx| window.draw(cx).clear(cx));
    visual.run_until_parked();
    assert_eq!(
        sizes.borrow().len(),
        1,
        "unchanged layout must not repeat the callback"
    );
    visual.simulate_resize(gpui::size(gpui::px(720.), gpui::px(480.)));
    visual.update(|window, cx| window.draw(cx).clear(cx));
    visual.run_until_parked();
    assert_eq!(sizes.borrow().last().copied(), Some((720., 480.)));
    assert_eq!(sizes.borrow().len(), 2);
}

/// Both kinds of scroll handle say where their area is: how far it has
/// scrolled (counted up from the start), how big its content is and how much
/// of it is on screen.
#[gpui::test]
fn scroll_handles_report_offset_content_and_viewport(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { ScrollHandle, VirtualListScrollHandle, v_virtual_list } from "gpui-base";
import { note } from "fixture";
export default class extends View {
  init(_, cx) {
    this.plain = ScrollHandle.new();
    this.rows = VirtualListScrollHandle.new();
    this.focus = cx.focus_handle();
    this.focus.focus();
  }
  render() {
    return div().size_full().track_focus(this.focus)
      .on_key_down((e, cx) => {
        if (e.key === "e") {
          this.plain.scroll_to_item(4);
          this.rows.scroll_to_bottom();
        }
        if (e.key === "r") for (const handle of [this.plain, this.rows]) {
          const offset = handle.offset(), content = handle.content_size(), viewport = handle.viewport_size();
          note(offset.x, offset.y, content.width, content.height, viewport.width, viewport.height);
        }
        cx.notify();
      })
      .child(div().id("plain").flex().flex_col().w(40).h(120).overflow_y_scroll().track_scroll(this.plain)
        .children([0, 1, 2, 3, 4].map(i => div().id("item-" + i).w(40).h(40).flex_none().child(String(i)))))
      .child(div().w(40).h(100).child(v_virtual_list("rows", 50, 20, (i) => String(i),
        (range) => Array.from({ length: range.end - range.start }, (_, i) => div().h(20).child(String(range.start + i))))
        .track_scroll(this.rows)));
  }
}"#,
    );
    let notes = Rc::new(RefCell::new(Vec::new()));
    let calls = notes.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_host_module(HostModule::new("fixture").function("note", move |a| {
                calls.borrow_mut().push([
                    a.number(0)?,
                    a.number(1)?,
                    a.number(2)?,
                    a.number(3)?,
                    a.number(4)?,
                    a.number(5)?,
                ]);
                Ok(HostValue::Null)
            }))
            .unwrap(),
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window =
        cx.add_window(|window, cx| Mounted(runtime.try_load(fixture.path(), window, cx).unwrap()));
    let mut visual = VisualTestContext::from_window(*window.deref(), cx);
    let mut read = |keys: &str| {
        notes.borrow_mut().clear();
        visual.simulate_keystrokes(keys);
        for _ in 0..3 {
            visual.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
            visual.run_until_parked();
        }
        notes.borrow().clone()
    };
    read("");
    // [offset.x, offset.y, content width, content height, viewport width, viewport height]
    assert_eq!(
        read("r"),
        vec![
            [0., 0., 40., 200., 40., 120.],
            [0., 0., 40., 1000., 40., 100.]
        ],
        "at the start"
    );
    read("e");
    assert_eq!(
        read("r"),
        vec![
            [0., 80., 40., 200., 40., 120.],
            [0., 900., 40., 1000., 40., 100.]
        ],
        "at the end"
    );
    visual.update(|window, _| window.remove_window());
    visual.run_until_parked();
}

#[gpui::test]
fn plain_mod_scroll_handles_reveal_children_once_without_moving_visible_items(
    cx: &mut TestAppContext,
) {
    cx.update(herdr_shell::init);
    for (overflow, horizontal) in [
        ("overflow_x_scroll", true),
        ("overflow_x_scrollbar", true),
        ("overflow_y_scroll", false),
        ("overflow_y_scrollbar", false),
    ] {
        let source = r#"
import { View, div } from "gpui-kit";
import { ScrollHandle } from "gpui-base";
import { note } from "fixture";
export default class extends View {
  init(_, cx) {
    this.scroll = ScrollHandle.new();
    this.scroll.scroll_to_item(4);
    this.focus = cx.focus_handle();
    this.focus.focus();
  }
  render() {
    return div().size_full().track_focus(this.focus)
      .on_key_down((e, cx) => {
        this.scroll.scroll_to_item(Number(e.key));
        cx.notify();
      })
      .child(div().id("area").flex().DIRECTION().w(WIDTH).h(HEIGHT).OVERFLOW().track_scroll(this.scroll).on_scroll_wheel(() => {})
        .children([0, 1, 2, 3, 4].map(i => div().id("item-" + i).w(40).h(40).flex_none()
          .on_click(() => note(i)).child(String(i)))));
  }
}"#.replace("OVERFLOW", overflow)
            .replace("DIRECTION", if horizontal { "flex_row" } else { "flex_col" })
            .replace("WIDTH", if horizontal { "120" } else { "40" })
            .replace("HEIGHT", if horizontal { "40" } else { "120" });
        let fixture = script_fixture(&source);
        let notes = Rc::new(RefCell::new(Vec::new()));
        let calls = notes.clone();
        herdr_shell::policy::set_default(
            Policy::new()
                .with_host_module(HostModule::new("fixture").function("note", move |a| {
                    calls.borrow_mut().push(a.number(0)? as usize);
                    Ok(HostValue::Null)
                }))
                .unwrap(),
        );
        let runtime = ShellRuntime::new_isolated().unwrap();
        let window = cx.add_window(|window, cx| {
            Mounted(runtime.try_load(fixture.path(), window, cx).unwrap())
        });
        let mut visual = VisualTestContext::from_window(*window.deref(), cx);
        for _ in 0..3 {
            visual.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
            visual.run_until_parked();
        }
        let position = |along| {
            if horizontal {
                gpui::point(gpui::px(along), gpui::px(20.))
            } else {
                gpui::point(gpui::px(20.), gpui::px(along))
            }
        };
        visual.simulate_click(position(100.), Default::default());
        assert_eq!(
            *notes.borrow(),
            vec![4],
            "{overflow}: the last child must be visible"
        );
        visual.simulate_keystrokes("3");
        for _ in 0..3 {
            visual.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
            visual.run_until_parked();
        }
        visual.simulate_click(position(10.), Default::default());
        assert_eq!(
            *notes.borrow(),
            vec![4, 2],
            "{overflow}: revealing a visible child must keep the offset"
        );
        visual.simulate_keystrokes("0");
        for _ in 0..3 {
            visual.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
            visual.run_until_parked();
        }
        visual.simulate_click(position(10.), Default::default());
        assert_eq!(
            *notes.borrow(),
            vec![4, 2, 0],
            "{overflow}: the first child must be visible again"
        );
        let delta = if horizontal {
            gpui::point(gpui::px(-80.), gpui::px(0.))
        } else {
            gpui::point(gpui::px(0.), gpui::px(-80.))
        };
        visual.simulate_mouse_move(position(20.), None, Default::default());
        visual.simulate_event(gpui::ScrollEvent {
            position: position(20.),
            delta: gpui::ScrollDelta::Pixels(delta),
            ..Default::default()
        });
        for _ in 0..3 {
            visual.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
            visual.run_until_parked();
        }
        visual.simulate_click(position(100.), Default::default());
        assert_eq!(
            *notes.borrow(),
            vec![4, 2, 0, 4],
            "{overflow}: manual scrolling must work after a consumed request"
        );
        visual.update(|window, _| window.remove_window());
        visual.run_until_parked();
    }
}

/// `scroll_to_bottom` means the end of the list as it is drawn next: asked
/// before the first frame, or in the handler that adds rows, it still lands on
/// the last row.
#[gpui::test]
fn a_virtual_list_scrolls_to_the_bottom_of_the_rows_it_draws_next(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { VirtualListScrollHandle, v_virtual_list } from "gpui-base";
import { note } from "fixture";
export default class extends View {
  init(_, cx) {
    this.count = 50;
    this.rows = VirtualListScrollHandle.new();
    this.rows.scroll_to_bottom();
    this.focus = cx.focus_handle();
    this.focus.focus();
  }
  render() {
    return div().size_full().track_focus(this.focus)
      .on_key_down((e, cx) => {
        this.count += 10;
        this.rows.scroll_to_bottom();
        cx.notify();
      })
      .child(div().w(40).h(100).child(v_virtual_list("rows", this.count, 20, (i) => String(i),
        (range) => {
          note(range.end);
          return Array.from({ length: range.end - range.start }, (_, i) => div().h(20).child(String(range.start + i)));
        })
        .track_scroll(this.rows)));
  }
}"#,
    );
    let drawn = Rc::new(Cell::new(0));
    let last = drawn.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_host_module(HostModule::new("fixture").function("note", move |a| {
                last.set(a.number(0)? as usize);
                Ok(HostValue::Null)
            }))
            .unwrap(),
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window =
        cx.add_window(|window, cx| Mounted(runtime.try_load(fixture.path(), window, cx).unwrap()));
    let mut visual = VisualTestContext::from_window(*window.deref(), cx);
    let settle = |visual: &mut VisualTestContext| {
        for _ in 0..3 {
            visual.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
            visual.run_until_parked();
        }
        drawn.get()
    };
    assert_eq!(
        settle(&mut visual),
        50,
        "asked before the first frame: the last row is drawn"
    );
    visual.simulate_keystrokes("a");
    assert_eq!(
        settle(&mut visual),
        60,
        "asked in the handler that added rows: the new last row is drawn"
    );
    visual.update(|window, _| window.remove_window());
    visual.run_until_parked();
}
