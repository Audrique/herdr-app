use super::*;
use gpui::VisualTestContext;
use std::ops::Deref;
use std::{
    cell::Cell,
    rc::Rc,
    sync::{Arc, atomic::Ordering},
    time::Instant,
};

mod close;
mod commands;
mod drag;
mod network;
mod scroll;

fn script_fixture(source: &str) -> tempfile::TempDir {
    let dir = crate::test_home();
    std::fs::write(dir.path().join("main.js"), source).unwrap();
    dir
}
