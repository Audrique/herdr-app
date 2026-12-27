use crate::{
    Capabilities, Policy, ShellRuntime,
    tests::window::{Probe, isolated_runtime},
};
use gpui::TestAppContext;
use std::{io::Read as _, net::TcpStream, time::Duration};

pub(super) fn probe(cx: &mut TestAppContext, source: &str) -> Probe {
    mount(
        cx,
        source,
        Capabilities::new().network_hosts(["127.0.0.1".to_owned()]),
        |_| {},
    )
}

pub(super) fn denied(cx: &mut TestAppContext, source: &str) -> String {
    mount(cx, source, Capabilities::new(), |_| {}).settle()
}

pub(crate) fn mount(
    cx: &mut TestAppContext,
    source: &str,
    capabilities: Capabilities,
    setup: impl FnOnce(&ShellRuntime),
) -> Probe {
    let runtime = isolated_runtime(cx);
    runtime.use_direct_http_for_tests();
    setup(&runtime);
    Probe::in_runtime(
        cx,
        runtime,
        "network.js",
        source,
        Policy::new().with_capabilities(capabilities),
    )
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
