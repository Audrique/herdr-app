use std::{
    io::{Read as _, Write as _},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use super::network_fixture::{denied, probe, read_headers};
use crate::tests::window::Probe;
use gpui::TestAppContext;
use tungstenite::Message;

use crate::Capabilities;

const FETCH_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      try {
        const response = await fetch("__URL__");
        this.state = `${response.status}|${response.ok}|${await response.text()}`;
      } catch (error) {
        this.state = `rejected:${error.message}`;
      }
      cx.notify();
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

const NET_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { connect } from "net";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      try {
        const socket = await connect("127.0.0.1", __PORT__);
        await socket.write("ping");
        const bytes = await socket.read(4);
        const eof = await socket.read(4);
        this.state = `${bytes instanceof Uint8Array}|${[...bytes].join(",")}|${eof === null}`;
        socket.close();
      } catch (error) {
        this.state = `rejected:${error.message}`;
      }
      cx.notify();
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

const NET_LIMIT_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { connect } from "net";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      const socket = await connect("127.0.0.1", __PORT__);
      const errors = [];
      try { await socket.write("x".repeat(1048577)); }
      catch (error) { errors.push(error.message); }
      try { await socket.read(1048577); }
      catch (error) { errors.push(error.message); }
      socket.close();
      this.state = errors.join("|");
      cx.notify();
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

const NET_PENDING_READ_CLOSE_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { connect } from "net";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      const socket = await connect("127.0.0.1", __PORT__);
      const reading = socket.read(1).catch(() => null).then((bytes) => {
        this.state = bytes === null ? "closed" : "unexpected data";
        cx.notify();
      });
      this.state = "read pending";
      cx.notify();
      await cx.sleep(50);
      socket.close();
      await reading;
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

const WEBSOCKET_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { WebSocket } from "websocket";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      const standardGlobal = typeof globalThis.WebSocket;
      try {
        await WebSocket.connect("wss://quotes.example.test/v2");
        this.state = "connected";
      } catch (error) {
        this.state = `${standardGlobal}|rejected:${error.message}`;
      }
      cx.notify();
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

const WEBSOCKET_HANDSHAKE_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { WebSocket } from "websocket";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      try {
        await WebSocket.connect("__URL__");
        this.state = "connected";
      } catch (error) {
        this.state = `rejected:${error.message}`;
      }
      cx.notify();
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

const WEBSOCKET_HEADERS_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { WebSocket } from "websocket";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      try {
        await WebSocket.connect("__URL__", { headers: __HEADERS__ });
        this.state = "connected";
      } catch (error) {
        this.state = `rejected:${error.message}`;
      }
      cx.notify();
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

const WEBSOCKET_MESSAGES_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { WebSocket } from "websocket";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      try {
        const socket = await WebSocket.connect("__URL__");
        await socket.write("client text");
        await socket.write(new Uint8Array([1, 2, 3]));
        const receivedText = await socket.read();
        const receivedBytes = await socket.read();
        this.state = `${receivedText}|${receivedBytes instanceof Uint8Array}|${[...receivedBytes].join(",")}`;
      } catch (error) {
        this.state = `rejected:${error.message}`;
      }
      cx.notify();
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

const WEBSOCKET_PENDING_READ_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { WebSocket } from "websocket";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      try {
        const socket = await WebSocket.connect("__URL__");
        const reading = socket.read().catch(() => undefined);
        await socket.write("while read is pending");
        await cx.sleep(10);
        await socket.close();
        await reading;
        this.state = "write-and-close-finished";
      } catch (error) {
        this.state = `rejected:${error.message}`;
      }
      cx.notify();
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

const WEBSOCKET_IDLE_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { WebSocket } from "websocket";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      this.socket = await WebSocket.connect("__URL__");
      this.state = "connected";
      cx.notify();
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

const WEBSOCKET_CLOSED_WRITE_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { WebSocket } from "websocket";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      try {
        const socket = await WebSocket.connect("__URL__");
        try { await socket.read(); } catch (_) {}
        await socket.write("after close");
        this.state = "write-resolved";
      } catch (error) {
        this.state = `rejected:${error.message}`;
      }
      cx.notify();
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

const WEBSOCKET_CONCURRENT_READ_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { WebSocket } from "websocket";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      const socket = await WebSocket.connect("__URL__");
      const first = socket.read().catch(() => undefined);
      try {
        await socket.read();
        this.state = "second-read-resolved";
      } catch (error) {
        this.state = `rejected:${error.message}`;
      }
      await socket.close();
      await first;
      cx.notify();
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

const WEBSOCKET_STALLED_WRITE_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { WebSocket } from "websocket";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      try {
        const socket = await WebSocket.connect("__URL__");
        const payload = "x".repeat(8 * 1024 * 1024);
        for (let attempt = 0; attempt < 32; attempt += 1) {
          await socket.write(payload);
        }
        this.state = "write-resolved";
      } catch (error) {
        this.state = `rejected:${error.message}`;
      }
      cx.notify();
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

#[gpui::test]
fn fetch_runs_off_thread_and_obeys_the_active_policy(cx: &mut TestAppContext) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("HTTP listener");
    let address = listener.local_addr().expect("listener address");
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("HTTP connection");
        let mut request = [0; 1024];
        let _ = stream.read(&mut request);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello")
            .expect("HTTP response");
    });

    let source = FETCH_PROBE.replace("__URL__", &format!("http://{address}/probe"));
    let mut script = probe(cx, &source);
    assert!(script.draw().contains("pending"));
    assert!(
        script.settle().contains("200|true|hello"),
        "fetch did not settle through the script boundary"
    );
    server.join().expect("HTTP server");
}

#[gpui::test]
fn net_connect_is_bounded_and_capability_gated(cx: &mut TestAppContext) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("TCP listener");
    let port = listener.local_addr().expect("listener address").port();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("TCP connection");
        let mut request = [0; 4];
        stream.read_exact(&mut request).expect("read ping");
        assert_eq!(&request, b"ping");
        stream.write_all(b"pong").expect("write pong");
    });

    let source = NET_PROBE.replace("__PORT__", &port.to_string());
    cx.executor().allow_parking();
    let mut script = probe(cx, &source);
    let expected = "true|112,111,110,103|true";
    let deadline = Instant::now() + Duration::from_secs(2);
    let rendered = wait_for_socket_snapshot(&mut script, expected, deadline);
    assert!(
        rendered.contains(expected),
        "raw TCP reads should preserve bytes and report EOF: {rendered}"
    );
    server.join().expect("TCP server");
}

#[gpui::test]
fn net_close_does_not_wait_for_a_pending_read(cx: &mut TestAppContext) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("TCP listener");
    let port = listener.local_addr().expect("listener address").port();
    let server = thread::spawn(move || -> std::io::Result<_> {
        let (mut stream, _) = listener.accept()?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        let count = stream.read(&mut [0])?;
        Ok((stream, count))
    });

    let source = NET_PENDING_READ_CLOSE_PROBE.replace("__PORT__", &port.to_string());
    cx.executor().allow_parking();
    let mut script = probe(cx, &source);
    let deadline = Instant::now() + Duration::from_secs(2);
    let pending = wait_for_socket_snapshot(&mut script, "read pending", deadline);
    assert!(pending.contains("read pending"), "{pending}");

    let started = Instant::now();
    let close_budget = Duration::from_millis(150);
    script
        .context
        .executor()
        .advance_clock(Duration::from_millis(50));
    let rendered = wait_for_socket_snapshot(&mut script, "closed", started + close_budget);
    let close_elapsed = started.elapsed();
    assert!(
        rendered.contains("closed") && close_elapsed < close_budget,
        "socket.close() did not unblock the pending read within {close_budget:?} ({close_elapsed:?}): {rendered}"
    );
    let (_peer, count) = server.join().expect("TCP server").expect("peer saw EOF");
    assert_eq!(count, 0);
}

#[gpui::test]
fn network_is_denied_by_default(cx: &mut TestAppContext) {
    let rendered = denied(cx, &FETCH_PROBE.replace("__URL__", "http://127.0.0.1:9/"));
    assert!(
        rendered.contains("rejected:") && rendered.contains("capabilities.network.hosts"),
        "{rendered}"
    );
}

#[gpui::test]
fn net_connect_is_denied_by_default(cx: &mut TestAppContext) {
    let rendered = denied(cx, &NET_PROBE.replace("__PORT__", "9"));
    assert!(
        rendered.contains("rejected:") && rendered.contains("capabilities.network.hosts"),
        "{rendered}"
    );
}

#[gpui::test]
fn websocket_is_denied_by_default(cx: &mut TestAppContext) {
    let rendered = denied(cx, WEBSOCKET_PROBE);
    assert!(
        rendered.contains("undefined|rejected:") && rendered.contains("capabilities.network.hosts"),
        "{rendered}"
    );
}

fn rejected_handshake(cx: &mut TestAppContext, source: &str, path: &str, response: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("WebSocket listener");
    let address = listener.local_addr().expect("listener address");
    let response = response.to_owned();

    // Runtime startup can take longer than the handshake. Stop accepting
    // when the probe completes, even if it failed before opening a socket.
    let (finished, observed) = mpsc::channel::<()>();
    let server = thread::spawn(move || {
        listener.set_nonblocking(true).unwrap();
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert_eq!(
                        observed.recv_timeout(Duration::from_millis(5)),
                        Err(mpsc::RecvTimeoutError::Timeout),
                        "probe finished without a handshake"
                    );
                }
                Err(error) => panic!("WebSocket accept failed: {error}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        let (request, end) = read_headers(&mut stream);
        stream
            .write_all(response.as_bytes())
            .expect("handshake response");
        String::from_utf8_lossy(&request[..end]).into_owned()
    });

    let source = source.replace("__URL__", &format!("ws://{address}/{path}"));
    let mut script = probe(cx, &source);
    let rendered = wait_for_socket_snapshot(
        &mut script,
        "rejected:",
        Instant::now() + Duration::from_secs(5),
    );
    drop(finished);
    let request = server.join().expect("WebSocket server");
    assert!(
        rendered.contains("rejected:") && !rendered.contains("pending"),
        "WebSocket.connect must wait for and report the server handshake: {rendered}"
    );
    request
}

const REJECT: &str = "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n";

#[gpui::test]
fn websocket_performs_a_real_handshake_off_thread(cx: &mut TestAppContext) {
    let request = rejected_handshake(cx, WEBSOCKET_HANDSHAKE_PROBE, "v2", REJECT);
    assert!(request.starts_with("GET /v2 HTTP/1.1"), "{request}");
    assert!(request.to_ascii_lowercase().contains("upgrade: websocket"));
}

#[gpui::test]
fn websocket_sends_ordinary_and_custom_protocol_headers(cx: &mut TestAppContext) {
    let source = WEBSOCKET_HEADERS_PROBE.replace(
        "__HEADERS__",
        r#"{
          "Accept-Language": "zh-CN",
          "User-Agent": "protocol-client/1",
          "X-Protocol-Region": "us"
        }"#,
    );
    let request = rejected_handshake(cx, &source, "headers", REJECT).to_ascii_lowercase();
    assert!(request.contains("accept-language: zh-cn\r\n"), "{request}");
    assert!(
        request.contains("user-agent: protocol-client/1\r\n"),
        "{request}"
    );
    assert!(request.contains("x-protocol-region: us\r\n"), "{request}");
}

#[gpui::test]
fn websocket_rejects_sensitive_handshake_headers_before_connecting(cx: &mut TestAppContext) {
    for header in [
        "authorization",
        "proxy-authorization",
        "cookie",
        "host",
        "connection",
        "upgrade",
        "sec-websocket-protocol",
        "sec-websocket-extensions",
        "sec-websocket-version",
        "sec-websocket-key",
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").expect("WebSocket listener");
        listener
            .set_nonblocking(true)
            .expect("nonblocking listener");
        let address = listener.local_addr().expect("listener address");
        let source = WEBSOCKET_HEADERS_PROBE
            .replace("__URL__", &format!("ws://{address}/denied"))
            .replace("__HEADERS__", &format!(r#"{{ "{header}": "secret" }}"#));
        let mut script = probe(cx, &source);
        let rendered = script.settle();
        assert!(
            rendered.contains("rejected:") && rendered.contains(header),
            "{rendered}"
        );
        assert_eq!(
            listener
                .accept()
                .expect_err("a rejected header must not reach the network")
                .kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[gpui::test]
fn websocket_redirect_does_not_escape_the_authorized_host(cx: &mut TestAppContext) {
    let target = TcpListener::bind("127.0.0.1:0").expect("redirect target listener");
    let target_port = target.local_addr().expect("target listener address").port();
    let response = format!(
        "HTTP/1.1 302 Found\r\nLocation: ws://localhost:{target_port}/denied\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    rejected_handshake(cx, WEBSOCKET_HANDSHAKE_PROBE, "redirect", &response);
    target.set_nonblocking(true).unwrap();
    assert_eq!(
        target
            .accept()
            .expect_err("WebSocket.connect followed a redirect to an unauthorized host")
            .kind(),
        std::io::ErrorKind::WouldBlock
    );
}

// The socket actor uses real I/O and delivers replies on the foreground clock.
fn websocket_result(script: &mut Probe) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let rendered = script.settle();
        if !rendered.contains("pending") || Instant::now() >= deadline {
            return rendered;
        }
        thread::sleep(Duration::from_millis(5));
        script
            .context
            .executor()
            .advance_clock(Duration::from_millis(10));
    }
}

#[gpui::test]
fn websocket_reads_and_writes_text_and_binary_messages(cx: &mut TestAppContext) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("WebSocket listener");
    let address = listener.local_addr().expect("listener address");
    // A close can reject a pending read. Keep the peer open until both messages arrive.
    let (may_close, close_permission) = mpsc::channel::<()>();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("WebSocket connection");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("bounded read");
        let mut socket = tungstenite::accept(stream).expect("WebSocket handshake");
        assert_eq!(
            socket.read().expect("client text"),
            Message::Text("client text".into())
        );
        assert_eq!(
            socket.read().expect("client binary"),
            Message::Binary(vec![1, 2, 3].into())
        );
        socket
            .send(Message::Text("server text".into()))
            .expect("server text");
        socket
            .send(Message::Binary(vec![4, 5, 6].into()))
            .expect("server binary");
        let _ = close_permission.recv();
        socket.close(None).expect("server close");
        socket.flush().expect("flush server close");
    });

    let source = WEBSOCKET_MESSAGES_PROBE.replace("__URL__", &format!("ws://{address}/messages"));
    let mut script = probe(cx, &source);
    let rendered = websocket_result(&mut script);
    let _ = may_close.send(());
    server.join().expect("WebSocket server");
    assert!(rendered.contains("server text|true|4,5,6"), "{rendered}");
}

#[gpui::test]
fn websocket_pending_read_does_not_block_write_or_close(cx: &mut TestAppContext) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("WebSocket listener");
    let address = listener.local_addr().expect("listener address");
    let (ready_to_close, ready_receiver) = mpsc::channel();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("WebSocket connection");
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("server read timeout");
        let mut socket = tungstenite::accept(stream).expect("WebSocket handshake");
        socket
            .send(Message::Ping(vec![7].into()))
            .expect("server ping");

        let mut saw_pong = false;
        let mut saw_text = false;
        let mut saw_close = false;
        let mut signaled = false;
        for _ in 0..3 {
            match socket.read() {
                Ok(Message::Pong(bytes)) if bytes.as_ref() == [7] => saw_pong = true,
                Ok(Message::Text(text)) if text == "while read is pending" => saw_text = true,
                Ok(message) if message.is_close() => saw_close = true,
                Ok(_) => {}
                Err(_) => break,
            }
            if !signaled && saw_pong && saw_text {
                signaled = true;
                let _ = ready_to_close.send(());
            }
        }
        (saw_pong, saw_text, saw_close)
    });

    let source =
        WEBSOCKET_PENDING_READ_PROBE.replace("__URL__", &format!("ws://{address}/pending"));
    let mut script = probe(cx, &source);
    script.context.run_until_parked();
    ready_receiver
        .recv_timeout(Duration::from_secs(2))
        .expect("client pong and write while read is pending");
    let rendered = websocket_result(&mut script);
    let server_events = server.join().expect("WebSocket server");
    assert_eq!(server_events, (true, true, true));
    assert!(rendered.contains("write-and-close-finished"), "{rendered}");
}

#[gpui::test]
fn websocket_answers_ping_while_javascript_has_no_pending_read(cx: &mut TestAppContext) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("WebSocket listener");
    let address = listener.local_addr().expect("listener address");
    let (connected, connected_receiver) = mpsc::channel();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("WebSocket connection");
        stream
            .set_read_timeout(Some(Duration::from_millis(500)))
            .expect("server read timeout");
        let mut socket = tungstenite::accept(stream).expect("WebSocket handshake");
        let _ = connected.send(());
        socket
            .send(Message::Ping(vec![9].into()))
            .expect("server ping");
        match socket.read() {
            Ok(Message::Pong(bytes)) => assert_eq!(bytes.as_ref(), [9]),
            other => panic!("idle client did not answer ping: {other:?}"),
        }
    });

    let source = WEBSOCKET_IDLE_PROBE.replace("__URL__", &format!("ws://{address}/idle"));
    let script = probe(cx, &source);
    script.context.run_until_parked();
    connected_receiver
        .recv_timeout(Duration::from_millis(500))
        .expect("client connected");

    server.join().expect("WebSocket server");
}

fn stalled_websocket<T>(
    cx: &mut TestAppContext,
    source: &str,
    open: impl FnOnce(TcpStream) -> T + Send + 'static,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("WebSocket listener");
    let address = listener.local_addr().expect("listener address");
    let (accepted, ready) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("WebSocket connection");
        let _peer = open(stream);
        accepted.send(()).expect("accepted signal");
        // A server-side timeout races the client's deadline and can reset the socket.
        // On a test panic the sender drops, which releases the peer as well.
        let _ = wait.recv();
    });
    let source = source.replace("__URL__", &format!("ws://{address}/stalled"));
    let mut script = probe(cx, &source);
    script.context.run_until_parked();
    ready
        .recv_timeout(Duration::from_secs(2))
        .expect("connected to the stalled server");
    let rendered = websocket_result(&mut script);
    release.send(()).expect("server held until client result");
    server.join().expect("WebSocket server");
    rendered
}

#[gpui::test]
fn websocket_connect_rejects_when_the_server_stalls_the_handshake(cx: &mut TestAppContext) {
    let rendered = stalled_websocket(cx, WEBSOCKET_HANDSHAKE_PROBE, |stream| stream);
    assert!(
        rendered.contains("rejected:") && rendered.contains("timed out"),
        "a stalled WebSocket handshake must reject before the server is released: {rendered}"
    );
}

#[gpui::test]
fn websocket_rejects_a_second_outstanding_read(cx: &mut TestAppContext) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("WebSocket listener");
    let address = listener.local_addr().expect("listener address");
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("WebSocket connection");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("bounded read");
        let mut socket = tungstenite::accept(stream).expect("WebSocket handshake");
        let _ = socket.read();
    });

    let source =
        WEBSOCKET_CONCURRENT_READ_PROBE.replace("__URL__", &format!("ws://{address}/reads"));
    let mut script = probe(cx, &source);
    let rendered = websocket_result(&mut script);
    assert!(
        rendered.contains("rejected:WebSocket.read() already has an outstanding read"),
        "{rendered}"
    );
    server.join().expect("WebSocket server");
}

#[gpui::test]
fn websocket_write_rejects_when_the_peer_stops_reading(cx: &mut TestAppContext) {
    let rendered = stalled_websocket(cx, WEBSOCKET_STALLED_WRITE_PROBE, |stream| {
        tungstenite::accept(stream).expect("WebSocket handshake")
    });
    assert!(
        rendered.contains("rejected:WebSocket write timed out"),
        "a stalled WebSocket write must reject before the server is released: {rendered}"
    );
}

#[gpui::test]
fn websocket_write_rejects_after_the_server_closes(cx: &mut TestAppContext) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("WebSocket listener");
    let address = listener.local_addr().expect("listener address");
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("WebSocket connection");
        let mut socket = tungstenite::accept(stream).expect("WebSocket handshake");
        socket.close(None).expect("queue close");
        socket.flush().expect("flush close");
    });

    let source = WEBSOCKET_CLOSED_WRITE_PROBE.replace("__URL__", &format!("ws://{address}/closed"));
    let mut script = probe(cx, &source);
    let rendered = websocket_result(&mut script);
    server.join().expect("WebSocket server");
    assert!(
        rendered.contains("rejected:WebSocket connection is closed"),
        "{rendered}"
    );
}

#[gpui::test]
fn fetch_reauthorizes_every_redirect_target(cx: &mut TestAppContext) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("HTTP listener");
    let address = listener.local_addr().expect("listener address");
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("HTTP connection");
        let mut request = [0; 1024];
        let _ = stream.read(&mut request);
        let response = format!(
            "HTTP/1.1 302 Found\r\nLocation: http://localhost:{}/denied\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            address.port()
        );
        stream.write_all(response.as_bytes()).expect("redirect");
    });

    let source = FETCH_PROBE.replace("__URL__", &format!("http://{address}/redirect"));
    let mut script = probe(cx, &source);
    let rendered = script.settle();
    assert!(
        rendered.contains("rejected:")
            && rendered.contains("redirect target")
            && rendered.contains("localhost"),
        "{rendered}"
    );
    server.join().expect("HTTP server");
}

#[gpui::test]
fn fetch_rejects_a_response_over_the_buffer_limit(cx: &mut TestAppContext) {
    const TOO_LARGE: usize = 8 * 1024 * 1024 + 1;
    let listener = TcpListener::bind("127.0.0.1:0").expect("HTTP listener");
    let address = listener.local_addr().expect("listener address");
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("HTTP connection");
        let mut request = [0; 1024];
        let _ = stream.read(&mut request);
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {TOO_LARGE}\r\nConnection: close\r\n\r\n"
        )
        .expect("headers");
        let body = vec![b'x'; TOO_LARGE];
        stream.write_all(&body).expect("oversized body");
    });

    let source = FETCH_PROBE.replace("__URL__", &format!("http://{address}/large"));
    let mut script = probe(cx, &source);
    let rendered = script.settle();
    assert!(
        rendered.contains("rejected:") && rendered.contains("8388608 byte limit"),
        "{rendered}"
    );
    server.join().expect("HTTP server");
}

#[gpui::test]
fn net_rejects_read_and_write_calls_over_the_per_call_limit(cx: &mut TestAppContext) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("TCP listener");
    let port = listener.local_addr().expect("listener address").port();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("TCP connection");
        stream
            .set_read_timeout(Some(std::time::Duration::from_millis(250)))
            .expect("timeout");
        let mut stream = stream;
        let mut byte = [0];
        let _ = stream.read(&mut byte);
    });

    let source = NET_LIMIT_PROBE.replace("__PORT__", &port.to_string());
    let mut script = probe(cx, &source);
    let rendered = script.settle();
    assert!(
        rendered.contains("socket write exceeded the 1048576 byte limit")
            && rendered.contains("socket read exceeded the 1048576 byte limit"),
        "{rendered}"
    );
    server.join().expect("TCP server");
}

#[gpui::test]
fn two_runtimes_keep_distinct_network_policies(cx: &mut TestAppContext) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("HTTP listener");
    let address = listener.local_addr().expect("listener address");
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("one allowed connection");
        let mut request = [0; 1024];
        let _ = stream.read(&mut request);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello")
            .expect("HTTP response");
    });
    let source = FETCH_PROBE.replace("__URL__", &format!("http://{address}/policy"));

    let mut allowed = probe(cx, &source);
    let mut denied = super::network_fixture::mount(cx, &source, Capabilities::new(), |_| {});
    allowed.context.run_until_parked();
    denied.context.run_until_parked();
    assert!(
        allowed.draw().contains("200|true|hello"),
        "allowed runtime lost its captured policy"
    );
    let denied = denied.draw();
    assert!(
        denied.contains("rejected:") && denied.contains("capabilities.network.hosts"),
        "{denied}"
    );
    server.join().expect("HTTP server");
}

fn wait_for_socket_snapshot(script: &mut Probe, expected: &str, deadline: Instant) -> String {
    // The socket reactor wakes the work from outside GPUI's test scheduler.
    loop {
        let rendered = script.settle();
        if rendered.contains(expected) || Instant::now() >= deadline {
            return rendered;
        }
        thread::sleep(Duration::from_millis(1));
    }
}
