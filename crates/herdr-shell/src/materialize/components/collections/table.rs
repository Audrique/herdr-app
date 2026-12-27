//! Row and column indices describe the complete table, including rows
//! outside a virtualized viewport. A caption has no native role.

use crate::{
    materialize::{MaterializeParts, dispatch_click},
    quickjs::ShellRuntime,
};
use gpui::{
    AnyElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    prelude::FluentBuilder as _,
};
use gpui_base::{Table, TableBody, TableCaption, TableCell, TableHead, TableHeader, TableRow};
use std::rc::Rc;

pub(in crate::materialize) fn table(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let behavior = &parts.behavior;
    let mut table = Table::new(SharedString::from(id))
        .when_some(behavior.row_count, |table, count| table.row_count(count))
        .when_some(behavior.column_count, |table, count| {
            table.column_count(count)
        });
    if let Some(label) = behavior.accessibility_label.clone() {
        table = table.accessibility_label(label);
    }
    part(runtime, parts, "Table", table)
}

pub(in crate::materialize) fn table_header(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    part(
        runtime,
        parts,
        "TableHeader",
        TableHeader::new(SharedString::from(id)),
    )
}

pub(in crate::materialize) fn table_body(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    part(
        runtime,
        parts,
        "TableBody",
        TableBody::new(SharedString::from(id)),
    )
}

pub(in crate::materialize) fn table_row(
    runtime: &Rc<ShellRuntime>,
    id: String,
    row_index: usize,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    part(
        runtime,
        parts,
        "TableRow",
        TableRow::new(SharedString::from(id), row_index),
    )
}

pub(in crate::materialize) fn table_head(
    runtime: &Rc<ShellRuntime>,
    id: String,
    column_index: usize,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    part(
        runtime,
        parts,
        "TableHead",
        TableHead::new(SharedString::from(id), column_index),
    )
}

pub(in crate::materialize) fn table_cell(
    runtime: &Rc<ShellRuntime>,
    id: String,
    column_index: usize,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    part(
        runtime,
        parts,
        "TableCell",
        TableCell::new(SharedString::from(id), column_index),
    )
}

/// A visual caption container. Base gives it no accessibility relationship to
/// the table; name the `Table` itself with `accessibility_label(...)`.
pub(in crate::materialize) fn table_caption(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    part(
        runtime,
        parts,
        "TableCaption",
        TableCaption::new(SharedString::from(id)),
    )
}

// These are ordinary stateful containers. Unlike native buttons, they
// need an explicit disabled check before installing the click listener.
fn part<E>(
    runtime: &Rc<ShellRuntime>,
    parts: Box<MaterializeParts>,
    name: &str,
    element: E,
) -> AnyElement
where
    E: Styled + ParentElement + StatefulInteractiveElement + IntoElement + 'static,
{
    let behavior = parts.keyed(name, &[]);
    let element = element.when_some(
        behavior.on_click.filter(|_| !behavior.disabled),
        |element, callback| {
            let runtime = Rc::downgrade(runtime);
            element.on_click(move |event, window, cx| {
                dispatch_click(&runtime, callback, event, window, cx);
            })
        },
    );
    let element = parts.stateful(element);
    parts.finish(element)
}
