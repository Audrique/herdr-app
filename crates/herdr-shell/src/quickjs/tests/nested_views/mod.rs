mod initialization;
mod ownership;
mod release;

use crate::quickjs::cancel_application_tasks;

use crate::host::policy::Policy;
use crate::quickjs::execution::context::{ContextBinding, context_object};
use crate::quickjs::execution::tasks;
use crate::quickjs::execution::tasks::task_count;
use crate::quickjs::views::nested::Mutation;
use crate::quickjs::{ShellRuntime, ViewType};
use crate::runtime::scope::ScopePhase;
use crate::runtime::{ApplicationGeneration, scope};
use crate::tests::window::{RootedScriptView, blank_window};
use rquickjs::Function;
use std::cell::Cell;
use std::rc::Rc;

use gpui::{ClickEvent, TestAppContext, VisualTestContext};
use rquickjs::{Object, Persistent};

fn child_type(runtime: &Rc<ShellRuntime>, source: &str) -> ViewType {
    let mut view_type = runtime
        .load_source("nested-child.js", source)
        .expect("load child view");
    view_type.application = Some(ApplicationGeneration::new(7));
    view_type
}
