use crate::{Policy, RenderSnapshot, ScriptView, ShellRuntime};
use gpui::{AppContext as _, Entity, IntoElement as _, TestAppContext, VisualTestContext};
use std::{ops::Deref, rc::Rc};

pub(crate) struct BlankWindow;

impl gpui::Render for BlankWindow {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        gpui::div()
    }
}

pub(crate) fn isolated_runtime(cx: &mut TestAppContext) -> Rc<ShellRuntime> {
    cx.update(crate::init);
    ShellRuntime::new().expect("runtime")
}

pub(crate) fn blank_window(cx: &mut TestAppContext) -> VisualTestContext {
    let window = cx.add_window(|_, _| BlankWindow);
    VisualTestContext::from_window(*window.deref(), cx)
}

pub(crate) fn shell_root(
    cx: &mut TestAppContext,
) -> (Entity<crate::ShellRoot>, &mut VisualTestContext) {
    cx.update(crate::init);
    cx.add_window_view(|window, cx| {
        let content = cx.new(|_| BlankWindow).into();
        crate::ShellRoot::new(content, window, cx)
    })
}

pub(crate) fn draw_view(context: &mut VisualTestContext, view: &Entity<ScriptView>) {
    let view = view.clone();
    context.draw(
        gpui::Point::default(),
        gpui::size(gpui::px(400.), gpui::px(300.)),
        move |_, _| view.into_any_element(),
    );
}

pub(crate) fn snapshot_text(context: &mut VisualTestContext, view: &Entity<ScriptView>) -> String {
    context.update(|_, cx| {
        view.read(cx)
            .snapshot()
            .map(RenderSnapshot::debug_tree)
            .unwrap_or_default()
    })
}

pub(crate) struct Probe {
    pub(crate) runtime: Rc<ShellRuntime>,
    pub(crate) view: Entity<ScriptView>,
    pub(crate) context: VisualTestContext,
}

impl Probe {
    pub(crate) fn new(cx: &mut TestAppContext, name: &str, source: &str, policy: Policy) -> Self {
        let runtime = isolated_runtime(cx);
        Self::in_runtime(cx, runtime, name, source, policy)
    }

    pub(crate) fn in_runtime(
        cx: &mut TestAppContext,
        runtime: Rc<ShellRuntime>,
        name: &str,
        source: &str,
        policy: Policy,
    ) -> Self {
        let mut context = blank_window(cx);
        let view = context
            .update(|window, cx| {
                runtime.load_view(policy, window, cx, || runtime.load_source(name, source))
            })
            .unwrap_or_else(|error| panic!("loading {name}: {error:#}"));
        Self {
            runtime,
            view,
            context,
        }
    }

    pub(crate) fn draw(&mut self) -> String {
        draw_view(&mut self.context, &self.view);
        snapshot_text(&mut self.context, &self.view)
    }

    pub(crate) fn settle(&mut self) -> String {
        self.context.run_until_parked();
        self.draw()
    }
}

pub(crate) struct RootedScriptView(pub(crate) gpui::Entity<ScriptView>);

impl gpui::Render for RootedScriptView {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        self.0.clone()
    }
}
