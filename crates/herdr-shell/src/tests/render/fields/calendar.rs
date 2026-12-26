use crate::ScriptView;
use crate::tests::render::render_error;
use crate::tests::window::{blank_window, draw_view, isolated_runtime, snapshot_text};
use gpui::{AppContext as _, TestAppContext};
use std::rc::Rc;

/// A single date is stored as one, not as a range with no end.
///
/// `set_value("2026-08-15")` and `set_value(["2026-08-01", null])` mean
/// different things to base — `Date::is_single`, `is_complete` and
/// `is_in_range` all answer differently — but they read back as the same
/// string, because a range whose end is unset renders as its start. So the
/// round trip a script can see agrees either way, and only the state behind it
/// tells them apart. That is what this asserts.
#[gpui::test]
fn a_single_calendar_date_is_not_stored_as_an_open_range(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View } from "gpui-kit";
import { v_flex, CalendarState } from "gpui-base";

export default class Picker extends View {
  init(_props, _cx) {
    this.calendar = CalendarState.new();
    this.calendar.set_value("2026-08-15");
  }
  render(_cx) {
    return v_flex().child(`value=${this.calendar.value()}`);
  }
}
"#;
    let view_type = runtime.load_source("single-date", source).expect("load");
    let mut context = blank_window(cx);
    let view = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect("instantiate");
    draw_view(&mut context, &view);

    let state = runtime
        .entities()
        .first_calendar()
        .expect("the script created a calendar state");
    let date = context.update(|_, cx| state.read(cx).date());
    assert!(
        matches!(date, gpui_base::Date::Single(Some(_))),
        "a plain string must select one day, not open a range: got {date:?}"
    );
    assert!(
        date.is_single(),
        "base has to agree it is a single date, because its own logic branches on that"
    );
}

/// Negative calendar years round-trip through set_value(), value(), and month_days().
#[gpui::test]
fn a_negative_calendar_year_survives_the_round_trip(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View } from "gpui-kit";
import { v_flex, CalendarState } from "gpui-base";

export default class Picker extends View {
  init(_props, _cx) {
    this.calendar = CalendarState.new();
    this.calendar.set_value("-0001-01-01");
    this.first = this.calendar.value();
    this.calendar.set_value(this.first);
    this.second = this.calendar.value();
    const grid = this.calendar.month_days();
    const negDay = grid.flat().flat().find((d) => d.startsWith("-0001-"));
    this.gridDay = negDay ?? "";
    this.calendar.set_value(this.gridDay);
    this.afterGrid = this.calendar.value();
  }
  render(_cx) {
    return v_flex()
      .child(`first=${this.first}`)
      .child(`second=${this.second}`)
      .child(`grid=${this.gridDay}`)
      .child(`afterGrid=${this.afterGrid}`);
  }
}
"#;
    let view_type = runtime.load_source("negative-date", source).expect("load");
    let mut context = blank_window(cx);
    let view = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect("instantiate");
    draw_view(&mut context, &view);
    let rendered = snapshot_text(&mut context, &view);
    assert!(rendered.contains("first=-0001-01-01"), "got: {rendered}");
    assert!(rendered.contains("second=-0001-01-01"), "got: {rendered}");
    assert!(rendered.contains("grid=-0001-"), "got: {rendered}");
    assert!(rendered.contains("afterGrid=-0001-"), "got: {rendered}");
}

/// A range is stored as one, and reads back as a pair.
///
/// The other half of the same wire question. A pair going in has to arrive as
/// `Date::Range`, and a range coming out has to arrive as a pair rather than
/// collapsing to its start — which is what would happen if the two directions
/// disagreed about how many slots a range takes.
#[gpui::test]
fn a_calendar_range_survives_the_round_trip_as_a_range(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View } from "gpui-kit";
import { v_flex, CalendarState } from "gpui-base";

export default class Picker extends View {
  init(_props, _cx) {
    // One state, read twice. Two would make which one the Rust side inspects
    // depend on a hash order.
    this.calendar = CalendarState.new();
    this.calendar.set_value(["2026-08-03", "2026-08-09"]);
    this.read = this.calendar.value();
    this.calendar.set_value(["2026-08-03", null]);
    this.open = this.calendar.value();
  }
  render(_cx) {
    // Joined rather than JSON, because the debug tree escapes quotes and an
    // assertion full of backslashes says less than the value it checks.
    const show = (v) => (Array.isArray(v) ? `pair(${v.join("|")})` : `single(${v})`);
    return v_flex()
      .child(`value=${show(this.read)}`)
      .child(`open=${show(this.open)}`);
  }
}
"#;
    let view_type = runtime.load_source("range", source).expect("load");
    let mut context = blank_window(cx);
    let view = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect("instantiate");
    draw_view(&mut context, &view);

    let state = runtime
        .entities()
        .first_calendar()
        .expect("the script created a calendar state");
    let date = context.update(|_, cx| state.read(cx).date());
    // The state was left holding the half-finished range, which is the case
    // worth pinning: it holds one date, exactly as a single selection does, and
    // only the variant tells them apart.
    assert!(
        matches!(date, gpui_base::Date::Range(Some(_), None)),
        "a pair with an unset end must stay a range, not become a single date: got {date:?}"
    );
    assert!(
        !date.is_single(),
        "base branches on this, and a range mistaken for a single date takes the \
         wrong branch in every one of them"
    );

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("value=pair(2026-08-03|2026-08-09)"),
        "a range must read back as a pair, not as its start: {tree}"
    );
    assert!(
        tree.contains("open=pair(2026-08-03|)"),
        "a range whose end is not chosen yet must stay a pair, which is the whole \
         difference between it and a single date: {tree}"
    );
}

/// A `CalendarState` answers the month grid, and moves it.
///
/// The grid is the reason the state is bound at all — which dates fall in
/// which week, where the neighbouring months' days go, and how many weeks the
/// month needs — so it is what the test pins down, on a month whose shape is
/// not in doubt. August 2026 begins on a Saturday, so the first week is six
/// days of July followed by the 1st, and the last week runs into September.
///
/// `prev_month` is asserted in the same test because a grid that never moved
/// would pass every assertion about a single month.
#[gpui::test]
fn a_calendar_state_answers_the_month_grid_and_moves_it(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex, CalendarState } from "gpui-base";

export default class Month extends View {
  init(_props, cx) {
    this.calendar = CalendarState.new();
    this.calendar.set_value("2026-08-15");
    // The state opens on today's month, so it is moved onto a known one: the
    // grid's shape is what is being asserted, and it has to be the same shape
    // whenever this test runs.
    while (this.calendar.year() > 2026 || (this.calendar.year() === 2026 && this.calendar.month() > 8)) {
      this.calendar.prev_month();
    }
    while (this.calendar.year() < 2026 || (this.calendar.year() === 2026 && this.calendar.month() < 8)) {
      this.calendar.next_month();
    }
    this.august = this.calendar.month_days()[0];
    this.calendar.prev_month();
    this.july = this.calendar.month_days()[0];
  }

  render(_cx) {
    return v_flex()
      .child(div().child(`weeks=${this.august.length}`))
      .child(div().child(`first=${this.august[0].join(",")}`))
      .child(div().child(`last=${this.august[this.august.length - 1].join(",")}`))
      .child(div().child(`moved=${this.july[1][0]}`))
      .child(div().child(`value=${this.calendar.value()}`));
  }
}
"#;
    let view_type = runtime.load_source("calendar", source).expect("load");
    let mut context = blank_window(cx);
    let view = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect("instantiate");
    draw_view(&mut context, &view);

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("weeks=6"),
        "August 2026 starts on a Saturday and needs six weeks: {tree}"
    );
    assert!(
        tree.contains(
            "first=2026-07-26,2026-07-27,2026-07-28,2026-07-29,2026-07-30,2026-07-31,2026-08-01"
        ),
        "the first week must lead with the previous month's days: {tree}"
    );
    assert!(
        tree.contains(
            "last=2026-08-30,2026-08-31,2026-09-01,2026-09-02,2026-09-03,2026-09-04,2026-09-05"
        ),
        "the last week must run into the next month: {tree}"
    );
    assert!(
        tree.contains("moved=2026-07-05"),
        "prev_month must answer a different grid, not the same one: {tree}"
    );
    assert!(
        tree.contains("value=2026-08-15"),
        "a single date must round-trip as a plain string: {tree}"
    );
}

/// Base's `DatePicker::new` takes the focus handle, so there is no picker to
/// build without one — and no builder to add one afterwards. The message has to
/// say both, because "expects a FocusHandle" alone reads like a call that could
/// be moved down the chain.
#[gpui::test]
fn a_date_picker_without_a_focus_handle_says_why_it_needs_one(cx: &mut TestAppContext) {
    let message = render_error(
        cx,
        "date-picker-handle",
        r#"
import { div, View } from "gpui-kit";
import { DatePicker } from "gpui-base";

export default class NoHandle extends View {
  render() { return DatePicker.new("due"); }
}
"#,
    );
    assert!(
        message.contains("DatePicker.new(id, focus_handle)"),
        "the error must name the constructor: {message}"
    );
    assert!(
        message.contains("cx.focus_handle()"),
        "and where a handle comes from: {message}"
    );
    assert!(
        message.contains("no builder to supply one later"),
        "and why it cannot simply be set afterwards: {message}"
    );
}

/// A picker holds no date, and in the shell it holds no keyboard either.
///
/// What it does hold is the trigger's focus handle and the announced open
/// state, and both are real: Tab lands on the handle the script created, and
/// `open` reaches the element that announces it.
///
/// Enter and Escape are the part that is missing, and the reason is worth
/// pinning down: base's `DatePicker` sets no key context, while every binding
/// base installs is scoped to one. `crates/component` supplies both — its own
/// `"DatePicker"` context and its own bindings — and the shell has no
/// key-binding layer to supply either. So the assertion below is that Escape
/// changes nothing. If it ever starts changing something, this test is the
/// place that says the `.d.ts` needs updating.
#[gpui::test]
fn a_date_picker_carries_focus_and_an_announced_open_state(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex, DatePicker } from "gpui-base";

export default class Due extends View {
  init(_props, cx) {
    this.focus = cx.focus_handle();
    this.open = false;
  }

  render(cx) {
    return v_flex()
      .w(400)
      .h(400)
      .child(
        DatePicker.new("due", this.focus)
          .open(this.open)
          .w(300)
          .h(40)
          .on_open_change((open, cx) => { this.open = open; cx.notify(); })
          .child(`open:${this.open}`));
  }
}
"#;
    let view_type = runtime.load_source("due.js", source).expect("load");
    let runtime_for_view = Rc::clone(&runtime);
    let (_root, context) = cx.add_window_view(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        let view = cx.new(|_| ScriptView::new(runtime_for_view, object));
        crate::view::root::ShellRoot::new(view.into(), window, cx)
    });
    context.update(|window, cx| window.draw(cx).clear(cx));

    let handles = runtime.entities().focus_handles();
    assert_eq!(handles.len(), 1, "the script created one focus handle");

    // The whole of what base wires for a picker: the constructor's handle is
    // its tab stop, so the window's focus order reaches the picker itself.
    context.update(|window, cx| window.focus_next(cx));
    assert_eq!(
        context.update(|window, cx| window.focused(cx)).as_ref(),
        Some(&handles[0]),
        "the constructor's handle must be the picker's tab stop"
    );

    // And the documented gap: no key context, so no binding matches and the
    // controlled open state never moves.
    context.simulate_keystrokes("escape");
    context.simulate_keystrokes("enter");
    context.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(
        context.update(|window, cx| window.focused(cx)).as_ref(),
        Some(&handles[0]),
        "nothing takes the keyboard away from the picker either"
    );
}
