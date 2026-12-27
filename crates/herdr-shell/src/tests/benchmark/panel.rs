use super::{ITERATIONS, ROUNDS};
use crate::{
    RenderSnapshot, ScriptView, ShellRuntime, materialize::materialize, quickjs::ViewObject,
    tests::window::BlankWindow,
};
use gpui::{AppContext as _, Entity, IntoElement as _, TestAppContext, VisualTestContext};
use std::{
    ops::Deref,
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Engine {
    Automatic,
    Interpreter,
}

pub(super) struct Panel {
    // Drop the persistent JS handle before its VM.
    object: ViewObject,
    pub(super) context: VisualTestContext,
    pub(super) runtime: Rc<ShellRuntime>,
}

impl Panel {
    pub(super) fn load(cx: &mut TestAppContext, source: &str, engine: Engine) -> Self {
        cx.update(crate::init);
        let runtime = match engine {
            Engine::Interpreter => ShellRuntime::new(),
            Engine::Automatic => ShellRuntime::new_jit(),
        }
        .expect("runtime");
        let view_type = runtime.load_source("benchmark-view", source).expect("load");

        let window = cx.add_window(|_, _| BlankWindow);
        let mut context = VisualTestContext::from_window(*window.deref(), cx);
        let object = context
            .update(|window, cx| runtime.instantiate(&view_type, window, cx))
            .expect("instantiate");

        Self {
            runtime,
            context,
            object,
        }
    }

    pub(super) fn build(&mut self) -> RenderSnapshot {
        self.build_batch(1)
    }

    pub(super) fn build_batch(&mut self, count: usize) -> RenderSnapshot {
        assert!(count > 0);
        self.context.update(|window, cx| {
            let mut draw = || {
                self.runtime
                    .build_snapshot(
                        &self.object,
                        None,
                        crate::host::policy::default(),
                        window,
                        cx,
                    )
                    .expect("render")
            };
            for _ in 1..count {
                draw();
            }
            draw()
        })
    }

    pub(super) fn compare_interpreter(&self, cx: &mut TestAppContext, source: &str, tree: &str) {
        let count = self.runtime.read_metrics().script_renders();
        assert!(count > 0);
        let mut interpreter = Panel::load(cx, source, Engine::Interpreter);
        for _ in 1..count {
            interpreter.build();
        }
        assert_eq!(interpreter.build().debug_tree(), tree);
        assert_eq!(interpreter.runtime.read_metrics().script_renders(), count);
    }

    pub(super) fn time_materialization(&mut self, snapshot: &RenderSnapshot) -> Duration {
        let mut fastest = Duration::MAX;
        // A draw owns the GPUI arena. Release its elements between batches.
        for _ in 0..ROUNDS {
            self.context.draw(
                gpui::Point::default(),
                gpui::size(gpui::px(800.), gpui::px(600.)),
                |window, cx| {
                    let started = Instant::now();
                    for _ in 0..ITERATIONS {
                        let element = materialize(&self.runtime, snapshot, window, cx);
                        std::hint::black_box(&element);
                    }
                    fastest = fastest.min(started.elapsed());
                    gpui::div().into_any_element()
                },
            );
        }
        fastest / ITERATIONS as u32
    }

    pub(super) fn time_repaints(self) -> Duration {
        let Self {
            runtime,
            mut context,
            object,
        } = self;
        let before = runtime.read_metrics().script_renders();
        let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime.clone(), object)));

        draw(&mut context, &view);
        let after_first_frame = runtime.read_metrics().script_renders();

        assert!(
            after_first_frame > before,
            "the initial frame must render the view"
        );
        let started = Instant::now();
        for _ in 0..ITERATIONS {
            draw(&mut context, &view);
        }
        let per_frame = started.elapsed() / ITERATIONS as u32;

        assert_eq!(
            runtime.read_metrics().script_renders(),
            after_first_frame,
            "{ITERATIONS} repaints of a clean view entered the VM"
        );
        per_frame
    }
}

fn draw(context: &mut VisualTestContext, view: &Entity<ScriptView>) {
    let view = view.clone();
    context.draw(
        gpui::Point::default(),
        gpui::size(gpui::px(800.), gpui::px(600.)),
        move |_, _| view.into_any_element(),
    );
}
