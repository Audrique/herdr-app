use super::*;

#[gpui::test]
fn mod_socket_writes_reads_and_reports_eof(cx: &mut TestAppContext) {
    use std::{
        io::{Read, Write},
        net::{Shutdown, TcpListener},
    };

    cx.executor().allow_parking();
    cx.update(herdr_shell::init);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let source = r#"
import { View, div } from "gpui-kit";
import { connect } from "net";
import { note } from "fixture";
export default class extends View {
  init(_, cx) {
    cx.spawn(async () => {
      const socket = await connect("127.0.0.1", __PORT__);
      await socket.write("pingé");
      const bytes = await socket.read(4);
      const eof = await socket.read(4);
      note(bytes instanceof Uint8Array, bytes?.length, bytes?.[0], eof === null);
      socket.close();
    });
  }
  render() { return div(); }
}"#
    .replace(
        "__PORT__",
        &listener.local_addr().unwrap().port().to_string(),
    );
    let fixture = script_fixture(&source);
    let seen = Rc::new(RefCell::new(None));
    let calls = seen.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_capabilities(capabilities())
            .with_host_module(HostModule::new("fixture").function("note", move |a| {
                calls.replace(Some((
                    a.boolean(0)?,
                    a.number(1)?,
                    a.number(2)?,
                    a.boolean(3)?,
                )));
                Ok(HostValue::Null)
            }))
            .unwrap(),
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window =
        cx.add_window(|window, cx| Mounted(runtime.try_load(fixture.path(), window, cx).unwrap()));
    cx.run_until_parked();

    let (mut peer, _) = listener.accept().unwrap();
    peer.set_nonblocking(false).unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    peer.set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let server = std::thread::spawn(move || {
        let mut request = [0; 6];
        peer.read_exact(&mut request).unwrap();
        assert_eq!(&request, "pingé".as_bytes());
        peer.write_all(&[0xfe]).unwrap();
        peer.shutdown(Shutdown::Write).unwrap();
    });
    let deadline = Instant::now() + Duration::from_secs(3);
    while seen.borrow().is_none() && Instant::now() < deadline {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(1));
    }
    server.join().unwrap();
    assert_eq!(*seen.borrow(), Some((true, 1.0, 254.0, true)));
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
}

#[gpui::test]
fn reload_releases_a_pending_tcp_read_without_a_close_hook(cx: &mut TestAppContext) {
    use std::io::Read as _;
    use std::net::TcpListener;

    cx.update(herdr_shell::init);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let source = r#"
import { View, div } from "gpui-kit";
import { nextCommand } from "herdr";
import { connect } from "net";
import { noteRead } from "fixture";
export default class extends View {
  init(_, cx) {
    cx.spawn(async () => {
      const socket = await connect("127.0.0.1", __PORT__);
      await nextCommand();
      noteRead();
      await socket.read(1);
    });
  }
  render() { return div(); }
}"#
    .replace(
        "__PORT__",
        &listener.local_addr().unwrap().port().to_string(),
    );
    let fixture = script_fixture(&source);
    let reading = Rc::new(Cell::new(false));
    let started = reading.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_capabilities(capabilities())
            .with_host_module(module(
                Instance {
                    name: "read-test".into(),
                    props: Value::Null,
                },
                44,
            ))
            .unwrap()
            .with_host_module(HostModule::new("fixture").function("noteRead", move |_| {
                started.set(true);
                Ok(HostValue::Null)
            }))
            .unwrap(),
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    let root = window
        .update(cx, |_, window, cx| {
            runtime.try_load(fixture.path(), window, cx).unwrap()
        })
        .unwrap();
    cx.run_until_parked();

    let (mut peer, _) = listener.accept().unwrap();
    peer.set_nonblocking(false).unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let peer = std::thread::spawn(move || peer.read(&mut [0]));
    set_shown_copies([44].into());
    assert!(send_command_to(44, "read"));
    cx.run_until_parked();
    assert!(reading.get());

    std::fs::write(
        fixture.path().join("main.js"),
        r#"
import { View, div } from "gpui-kit";
export default class extends View { render() { return div(); } }
"#,
    )
    .unwrap();
    window
        .update(cx, |_, window, cx| {
            runtime.reload_now(&root, window, cx).unwrap()
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(
        peer.join().unwrap().expect("the old socket is still open"),
        0
    );
    set_shown_copies(Default::default());
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
}

#[gpui::test]
fn explicit_host_cancellation_drops_work_and_settles_once(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let fixture = script_fixture(
        r#"
import { View, div } from "gpui-kit";
import { wait, ready, note } from "fixture";
export default class extends View {
  init(_props, cx) {
    cx.spawn(async () => {
      const pending = wait();
      pending.cancel();
      pending.cancel();
      note(await pending);
      const done = ready();
      note(await done);
      done.cancel();
      done.cancel();
    });
  }
  render() { return div(); }
}"#,
    );
    struct Dropped(Arc<std::sync::atomic::AtomicUsize>);
    impl Drop for Dropped {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    let dropped = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let work = dropped.clone();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let calls = seen.clone();
    herdr_shell::policy::set_default(
        Policy::new()
            .with_host_module(
                HostModule::new("fixture")
                    .cancellable_async_function("wait", HostValue::Array(vec![]), move |_| {
                        let guard = Dropped(work.clone());
                        Ok(async move {
                            let _guard = guard;
                            std::future::pending::<herdr_shell::HostResult>().await
                        })
                    })
                    .cancellable_async_function("ready", HostValue::Null, |_| {
                        Ok(async { Ok(HostValue::Number(7.0)) })
                    })
                    .function("note", move |a| {
                        calls.borrow_mut().push(a.value(0)?.clone());
                        Ok(HostValue::Null)
                    }),
            )
            .unwrap(),
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window =
        cx.add_window(|window, cx| Mounted(runtime.try_load(fixture.path(), window, cx).unwrap()));
    cx.run_until_parked();
    assert_eq!(
        *seen.borrow(),
        [HostValue::Array(vec![]), HostValue::Number(7.0)]
    );
    assert_eq!(dropped.load(Ordering::Relaxed), 1);
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
}
