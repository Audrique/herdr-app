const TEMPLATE: &str = r#"
import { View, div } from "gpui-kit";
import { v_flex, h_flex, Button } from "gpui-base";

export default class Grid extends View {
  init() {
    this.rows = __ROWS__;
    this.columns = __COLUMNS__;
  }

  cell(row, column) {
    return div()
      .flex()
      .items_center()
      .justify_center()
      .w(90)
      .h(24)
      .px(6)
      .rounded(4)
      .bg(`#f8f8f8`)
      .text_color(`#111111`)
      .text_sm()
      .child(`${row}:${column}`);
  }

  row(row) {
    const cells = [];
    for (let column = 0; column < this.columns; column += 1) {
      cells.push(this.cell(row, column));
    }
    return h_flex().gap(6).py(2).children(cells);
  }

  render(cx) {
    const rows = [];
    for (let row = 0; row < this.rows; row += 1) {
      rows.push(this.row(row));
    }
    return v_flex()
      .size_full()
      .p(12)
      .gap(4)
      .bg(`#ffffff`)
      .children(rows)
      .child(Button.new("refresh").px(10).py(4).rounded(6).bg(`#2563eb`).child("Refresh"));
  }
}
"#;

#[cfg(not(debug_assertions))]
pub(super) const COMPUTE_TEMPLATE: &str = r#"
import { View, div } from "gpui-kit";

function layoutKernel(batches, seed) {
  let checksum = seed;
  for (let batch = 0; batch < batches; batch += 1) {
    let a = 0;
    let b = 1;
    for (let i = 0; i < 40; i += 1) {
      const next = a + b;
      a = b;
      b = next;
    }
    checksum = b;
  }
  return checksum;
}

export default class NumericLayout extends View {
  render(cx) {
    return div().child(`layout:${layoutKernel(100, 0)}`);
  }
}
"#;

#[cfg(not(debug_assertions))]
pub(super) const MIXED_MARKET_TEMPLATE: &str = r#"
import { View, div } from "gpui-kit";

function quoteScore(seed, index) {
  let previous = seed;
  let current = seed + index + 1;
  let aggregate = 0;
  for (let sample = 0; sample < 32; sample += 1) {
    const next = previous + current;
    previous = current;
    current = next;
    aggregate += current & 2047;
  }
  return aggregate;
}

function compareQuotes(left, right) {
  return right.score - left.score;
}

export default class MarketPanel extends View {
  render(cx) {
    const quotes = [];
    let total = 0;
    for (let index = 0; index < 96; index += 1) {
      const score = quoteScore(17, index);
      total += score;
      quotes.push({ index, score });
    }
    quotes.sort(compareQuotes);

    const visible = [];
    for (let rank = 0; rank < 12; rank += 1) {
      const quote = quotes[rank];
      visible.push(
        div()
          .h_flex()
          .justify_between()
          .child(`SYM${quote.index}`)
          .child(`${quote.score}`),
      );
    }
    return div().v_flex().gap(2).child(`total:${total}`).children(visible);
  }
}
"#;

pub(super) fn source(rows: usize, columns: usize) -> String {
    TEMPLATE
        .replace("__ROWS__", &rows.to_string())
        .replace("__COLUMNS__", &columns.to_string())
}
