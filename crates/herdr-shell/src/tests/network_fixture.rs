use std::{io::Read as _, net::TcpStream, ops::Deref, rc::Rc, time::Duration};

use gpui::{Entity, IntoElement as _, TestAppContext, VisualTestContext};

use crate::{Capabilities, ScriptView, ShellRuntime};

type Probe = (Rc<ShellRuntime>, Entity<ScriptView>, VisualTestContext);

pub(super) fn probe(cx: &mut TestAppContext, source: &str) -> Probe {
    mount(
        cx,
        source,
        Capabilities::new().network_hosts(["127.0.0.1".to_owned()]),
        |_| {},
    )
}

pub(super) fn denied(cx: &mut TestAppContext, source: &str) -> String {
    let (_runtime, view, mut context) = mount(cx, source, Capabilities::new(), |_| {});
    context.run_until_parked();
    draw(&mut context, &view);
    snapshot(&mut context, &view)
}

pub(crate) fn mount(
    cx: &mut TestAppContext,
    source: &str,
    capabilities: Capabilities,
    setup: impl FnOnce(&ShellRuntime),
) -> Probe {
    cx.update(crate::init);
    crate::set_capabilities(capabilities);
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    runtime.use_direct_http_for_tests();
    cx.update(|cx| runtime.set_global(cx));
    setup(&runtime);
    let view_type = runtime.load_source("network.js", source).expect("load");
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let view = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect("instantiate");
    (runtime, view, context)
}

// A TCP read can split the last header or include the start of the body.
pub(super) fn read_headers(stream: &mut TcpStream) -> (Vec<u8>, usize) {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("read timeout");
    let mut request = Vec::new();
    let mut buffer = [0; 1024];
    loop {
        let read = stream.read(&mut buffer).expect("HTTP request");
        assert_ne!(read, 0, "connection closed before HTTP headers");
        request.extend_from_slice(&buffer[..read]);
        if let Some(end) = request.windows(4).position(|window| window == b"\r\n\r\n") {
            return (request, end + 4);
        }
    }
}

pub(crate) fn draw(context: &mut VisualTestContext, view: &Entity<ScriptView>) {
    let view = view.clone();
    context.draw(
        gpui::Point::default(),
        gpui::size(gpui::px(400.), gpui::px(300.)),
        move |_, _| view.into_any_element(),
    );
}

pub(crate) fn snapshot(context: &mut VisualTestContext, view: &Entity<ScriptView>) -> String {
    context.update(|_, cx| {
        view.read(cx)
            .snapshot()
            .map(crate::RenderSnapshot::debug_tree)
            .unwrap_or_default()
    })
}

pub(super) struct Empty;

impl gpui::Render for Empty {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        gpui::div()
    }
}
