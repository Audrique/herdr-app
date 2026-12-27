use crate::tests::render::{render_spec, script_object};
use crate::tests::window::{draw_view, isolated_runtime};
use crate::{ScriptView, ShellRuntime};
use gpui::{AppContext as _, TestAppContext};

/// A table is composed, not driven: the script nests the groups, rows and
/// cells itself, and the one-based indices ride in the constructors because a
/// cell that does not know its column announces itself in the wrong place.
#[gpui::test]
fn a_table_describes_its_shape_and_its_accessibility_indices(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { Table, TableHeader, TableBody, TableRow, TableHead, TableCell, TableCaption } from "gpui-base";

export default class Positions extends View {
  init() { this.picked = -1; }
  render(cx) {
    const columns = ["Symbol", "Last"];
    const rows = [["AAPL", "228.52"], ["MSFT", "417.14"]];
    return Table.new("positions")
      .accessibility_label("Open positions")
      .row_count(200)
      .column_count(columns.length)
      .child(TableCaption.new("positions-caption").child("Open positions"))
      .child(
        TableHeader.new("positions-header").child(
          TableRow.new("positions-head-row", 1).children(
            columns.map((name, index) =>
              TableHead.new(`positions-head-${index}`, index + 1).child(name)))))
      .child(
        TableBody.new("positions-body").children(
          rows.map((cells, row) =>
            TableRow.new(`positions-row-${row}`, row + 2)
              .hover((el) => el.bg(`#ffffff`))
              .on_click((_event, cx) => { this.picked = row; cx.notify(); })
              .children(
                cells.map((value, column) =>
                  TableCell.new(`positions-cell-${row}-${column}`, column + 1)
                    .child(value))))));
  }
}
"#;
    let view_type = runtime.load_source("table", source).expect("load");
    let (object, mut context) = script_object(cx, &runtime, &view_type);

    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("the Table family must be supported");

    assert!(
        tree.contains("Table \"positions\""),
        "missing table root: {tree}"
    );
    assert!(
        tree.contains(":row_count") && tree.contains(":column_count"),
        "the whole table's size must survive into the description: {tree}"
    );
    assert!(
        tree.contains(":accessibility_label[Str(\"Open positions\")]"),
        "the table name must survive into the description: {tree}"
    );
    // The body's first row is the second row of the table, because the header
    // row is the first — which is exactly the arithmetic an index exists to
    // record, and exactly what a plain nest of divs cannot say.
    assert!(
        tree.contains("TableRow \"positions-row-0\" #2"),
        "a row must carry its one-based index: {tree}"
    );
    assert!(
        tree.contains("TableCell \"positions-cell-0-1\" #2"),
        "a cell must carry its one-based column index: {tree}"
    );
    assert!(
        tree.contains("TableCaption \"positions-caption\""),
        "the caption slot must be described: {tree}"
    );
    assert!(
        tree.contains(":on_click"),
        "a row is where a table's click lands, so the handler must be described: {tree}"
    );

    // And the whole thing has to materialize: every part is a `Stateful<Div>`,
    // so a state style that had nowhere to land would fail here rather than in
    // a story.
    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime, object)));
    draw_view(&mut context, &view);
}

/// A one-based index is not advisory. Zero is not "close enough" to the first
/// column; it is every cell announced one place to the left, so it is refused
/// where the script wrote it rather than cast into something plausible.
#[gpui::test]
fn a_table_index_below_one_is_refused_at_the_call_site(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { TableCell } from "gpui-base";

export default class BadTable extends View {
  render(cx) { return TableCell.new("cell", 0).child("AAPL"); }
}

"#;
    let view_type = runtime.load_source("bad-table", source).expect("load");
    let error = render_spec(cx, &runtime, &view_type)
        .expect_err("a zero column index must fail at the script call site");

    assert!(
        error.to_string().contains("whole number of at least 1"),
        "the error must say what a valid index is: {error}"
    );
}

#[gpui::test]
fn accessibility_counts_and_positions_reject_invalid_numbers(cx: &mut TestAppContext) {
    cx.update(crate::init);

    for (name, expression, expected) in [
        (
            "position-zero",
            "Tab.new('tab').set_position(0, 2)",
            "set_position",
        ),
        (
            "position-after-size",
            "Tab.new('tab').set_position(3, 2)",
            "set_position",
        ),
        (
            "position-fraction",
            "Tab.new('tab').set_position(1.5, 2)",
            "set_position",
        ),
        (
            "position-f32-rounding",
            "Tab.new('tab').set_position(16777217, 16777216)",
            "set_position",
        ),
        (
            "row-f32-rounding",
            "Table.new('table').row_count(1.00000001)",
            "row_count",
        ),
        (
            "column-unsafe",
            "Table.new('table').column_count(9007199254740992)",
            "column_count",
        ),
        (
            "tab-index-f32-rounding",
            "Tab.new('tab').tab_index(-1.00000001)",
            "tab_index",
        ),
        (
            "row-negative",
            "Table.new('table').row_count(-1)",
            "row_count",
        ),
        (
            "column-fraction",
            "Table.new('table').column_count(2.5)",
            "column_count",
        ),
        (
            "progress-nan",
            "Progress.new('progress').value(NaN)",
            "value",
        ),
    ] {
        let runtime = ShellRuntime::new().expect("runtime");
        let source = format!(
            "import {{ View }} from 'gpui-kit'; import {{ Tab, Table, Progress }} from 'gpui-base'; export default class Bad extends View {{ render() {{ return {expression}; }} }}"
        );
        let view_type = runtime.load_source(name, &source).expect("load");
        let error = render_spec(cx, &runtime, &view_type)
            .expect_err("an invalid accessibility number must fail at its call site");
        assert!(
            error.to_string().contains(expected),
            "{name} must identify {expected}: {error}"
        );
    }
}
