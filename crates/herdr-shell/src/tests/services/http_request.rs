use std::{
    io::{Read as _, Write as _},
    net::TcpListener,
    thread,
};

use gpui::TestAppContext;

use super::network_fixture::{probe, read_headers};
use crate::tests::window::{draw_view, snapshot_text};

const POST_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      try {
        const response = await fetch("__URL__", {
          method: "POST",
          headers: {
            "Accept": "application/json",
            "Authorization": "Bearer access-token",
            "Content-Type": "application/x-www-form-urlencoded",
          },
          body: "grant_type=refresh_token&refresh_token=refresh-token",
        });
        const text = response.text();
        this.state = `${response.status}|${text instanceof Promise}|${await text}`;
      } catch (error) {
        this.state = `rejected:${error.message}`;
      }
      cx.notify();
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

const PUT_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      try {
        const response = await fetch("__URL__", {
          method: "PUT",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ id: 7, mode: "add" }),
        });
        this.state = `${response.status}|${await response.text()}`;
      } catch (error) {
        this.state = `rejected:${error.message}`;
      }
      cx.notify();
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

const BAD_METHOD_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      try {
        await fetch("__URL__", { method: "not a method" });
        this.state = "sent";
      } catch (error) {
        this.state = `rejected:${error.message}`;
      }
      cx.notify();
    });
  }
  render() { return v_flex().child(this.state); }
}
"#;

const JSON_PROBE: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "pending";
    cx.spawn(async (cx) => {
      const response = await fetch("__URL__");
      const json = response.json();
      const value = await json;
      this.state = `${json instanceof Promise}|${value.answer}`;
      cx.notify();
    });
  }
  render(cx) { return v_flex().child(this.state); }
}
"#;

/// A regression here would silently turn OAuth token exchanges into GETs, or
/// drop bearer credentials before they leave the capability-gated boundary.
#[gpui::test]
fn fetch_posts_string_bodies_with_custom_headers(cx: &mut TestAppContext) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("HTTP listener");
    let address = listener.local_addr().expect("listener address");
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("HTTP connection");
        let request = read_request(&mut stream);
        assert!(request.starts_with("POST /token HTTP/1.1\r\n"), "{request}");
        assert!(
            request.contains("accept: application/json\r\n"),
            "{request}"
        );
        assert!(
            request.contains("authorization: Bearer access-token\r\n"),
            "{request}"
        );
        assert!(
            request.contains("content-type: application/x-www-form-urlencoded\r\n"),
            "{request}"
        );
        assert!(
            request.ends_with("grant_type=refresh_token&refresh_token=refresh-token"),
            "{request}"
        );
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .expect("HTTP response");
    });

    let source = POST_PROBE.replace("__URL__", &format!("http://{address}/token"));
    let (_runtime, view, mut context) = probe(cx, &source);
    context.run_until_parked();
    draw_view(&mut context, &view);
    let rendered = snapshot_text(&mut context, &view);
    assert!(rendered.contains("200|true|ok"), "{rendered}");
    server.join().expect("HTTP server");
}

/// A method is not a short list. Which methods may reach which host is the
/// capability policy's decision, and it already takes the method -- so `fetch`
/// parses one rather than choosing from two, and a REST API that updates with
/// `PUT` is reachable without a second policy to keep in step with the first.
#[gpui::test]
fn fetch_sends_any_http_method(cx: &mut TestAppContext) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("HTTP listener");
    let address = listener.local_addr().expect("listener address");
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("HTTP connection");
        let request = read_request(&mut stream);
        assert!(request.starts_with("PUT /groups HTTP/1.1\r\n"), "{request}");
        assert!(
            request.contains("content-type: application/json\r\n"),
            "{request}"
        );
        assert!(request.ends_with(r#"{"id":7,"mode":"add"}"#), "{request}");
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .expect("HTTP response");
    });

    let source = PUT_PROBE.replace("__URL__", &format!("http://{address}/groups"));
    let (_runtime, view, mut context) = probe(cx, &source);
    context.run_until_parked();
    draw_view(&mut context, &view);
    let rendered = snapshot_text(&mut context, &view);
    assert!(rendered.contains("200|ok"), "{rendered}");
    server.join().expect("HTTP server");
}

/// What is refused is a string that is not a method at all, and it is refused
/// before anything reaches the network.
#[gpui::test]
fn fetch_refuses_a_method_that_is_not_one(cx: &mut TestAppContext) {
    let source = BAD_METHOD_PROBE.replace("__URL__", "http://127.0.0.1:9/groups");
    let (_runtime, view, mut context) = probe(cx, &source);
    context.run_until_parked();
    draw_view(&mut context, &view);
    let rendered = snapshot_text(&mut context, &view);
    assert!(
        rendered.contains("rejected:") && rendered.contains("is not an HTTP method"),
        "{rendered}"
    );
}

#[gpui::test]
fn fetch_json_returns_a_promise(cx: &mut TestAppContext) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("HTTP listener");
    let address = listener.local_addr().expect("listener address");
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("HTTP connection");
        read_headers(&mut stream);
        stream
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\nConnection: close\r\n\r\n{\"answer\":42}",
            )
            .expect("HTTP response");
    });

    let source = JSON_PROBE.replace("__URL__", &format!("http://{address}/json"));
    let (_runtime, view, mut context) = probe(cx, &source);
    context.run_until_parked();
    draw_view(&mut context, &view);
    let rendered = snapshot_text(&mut context, &view);
    assert!(rendered.contains("true|42"), "{rendered}");
    server.join().expect("HTTP server");
}

fn read_request(stream: &mut std::net::TcpStream) -> String {
    let (mut request, header_end) = read_headers(stream);
    let mut buffer = [0; 1024];
    let headers = String::from_utf8_lossy(&request[..header_end]);
    let content_length = headers
        .lines()
        .find_map(|line| line.strip_prefix("content-length: "))
        .expect("content length")
        .parse::<usize>()
        .expect("numeric content length");
    while request.len() < header_end + content_length {
        let read = stream.read(&mut buffer).expect("HTTP request body");
        assert_ne!(read, 0, "connection closed before HTTP request body");
        request.extend_from_slice(&buffer[..read]);
    }
    String::from_utf8(request).expect("UTF-8 request")
}
