use super::connect::connect_error;
use super::fixtures::test_core;
use super::*;

#[test]
fn startup_errors_keep_the_cores_message_and_recovery_hint() {
    let stderr = json!({"error": {
        "kind": "unavailable", "message": "the core pipe cannot be accessed",
        "hint": "stop it with hc server stop in an elevated terminal"
    }})
    .to_string();
    assert_eq!(
        connect_error(&stderr).unwrap().to_string(),
        "the core pipe cannot be accessed\n\nstop it with hc server stop in an elevated terminal"
    );
    assert!(connect_error("not JSON").is_none());
}

#[test]
fn calls_after_disconnect_fail_without_waiting_for_a_reply() {
    let core = offline();
    let start = std::time::Instant::now();
    assert!(
        core.call("doc.get", json!({"name":"herdr-app"}))
            .unwrap_err()
            .to_string()
            .contains("lost the core")
    );
    assert!(start.elapsed() < Duration::from_secs(1));
    assert!(core.routes.lock().unwrap().replies.is_empty());
}

#[test]
fn run_sends_initial_size_and_display_together() {
    let (core, frames) = test_core(false);
    let routes = core.routes.clone();
    let display = json!({"fg": "#25272c", "bg": "#ffffff", "cursor": "#25272c", "cell": [9, 18]});
    let expected = display.clone();
    let peer = std::thread::spawn(move || {
        let frame = frames.recv().unwrap();
        let request: Value = serde_json::from_slice(&frame[HEADER..]).unwrap();
        assert_eq!(request["method"], "terminal.run");
        assert_eq!(request["params"]["size"], json!({"cols": 80, "rows": 24}));
        assert_eq!(request["params"]["display"], expected);
        routes
            .lock()
            .unwrap()
            .replies
            .remove(&request["id"].as_u64().unwrap())
            .unwrap()
            .send(Ok(json!({"address": "t1"})))
            .unwrap();
    });
    assert_eq!(
        core.run(vec![], None, json!({}), None, Some((80, 24)), display)
            .unwrap(),
        "t1"
    );
    peer.join().unwrap();
}

#[test]
fn an_older_relay_path_gets_an_active_attach_before_its_paint_is_drawn() {
    let (mut core, frames) = test_core(false);
    Arc::get_mut(&mut core).unwrap().hello = json!({"features":["size_control"]});
    let routes = core.routes.clone();
    let peer = std::thread::spawn(move || {
        let request = || {
            let frame = frames.recv_timeout(Duration::from_secs(1)).unwrap();
            serde_json::from_slice::<Value>(&frame[HEADER..]).unwrap()
        };
        let first = request();
        assert_eq!(first["params"]["resumed"], true);
        assert_eq!(first["params"]["size_control"], true);
        let reply = |request: Value, channel, paint: &[u8]| {
            let mut routes = routes.lock().unwrap();
            routes
                .early
                .insert(channel, vec![Stream::Data(paint.to_vec())]);
            routes
                .replies
                .remove(&request["id"].as_u64().unwrap())
                .unwrap()
                .send(Ok(json!({"channel": channel, "size_control": false})))
                .unwrap();
        };
        reply(first, 7, b"wrong grid");
        let second = request();
        assert_eq!(second["params"]["resumed"], false);
        assert_eq!(second["params"]["size_control"], false);
        assert_eq!(second["params"]["cols"], 120);
        assert_eq!(second["params"]["rows"], 40);
        reply(second, 8, b"fitted grid");
        assert_eq!(
            frames.recv_timeout(Duration::from_secs(1)).unwrap(),
            encode(7, CLOSE, &[])
        );
    });
    let attached = core.attach("older/t1", 120, 40, json!({}), true).unwrap();
    assert!(!attached.size_control);
    assert_eq!(attached.channel, 8);
    assert!(
        matches!(attached.stream.try_recv(), Ok(Stream::Data(bytes)) if bytes == b"fitted grid")
    );
    peer.join().unwrap();
}

#[test]
fn replies_are_tagged_only_on_capable_attach_channels() {
    let (core, frames) = test_core(false);
    core.routes.lock().unwrap().automatic_input.insert(7);
    core.automatic_input(7, b"\x1b");
    core.automatic_input(7, b"[48;24;80t");
    core.input(7, b"x");
    core.automatic_input(8, b"old core reply");
    core.automatic_input(7, b"");
    let sent: Vec<_> = frames
        .try_iter()
        .map(|frame| (frame[4], frame[HEADER..].to_vec()))
        .collect();
    assert_eq!(
        sent,
        vec![
            (AUTOMATIC_INPUT, b"\x1b".to_vec()),
            (AUTOMATIC_INPUT, b"[48;24;80t".to_vec()),
            (DATA, b"x".to_vec()),
            (DATA, b"old core reply".to_vec()),
        ]
    );
}

#[test]
#[ignore = "requires an isolated HC_SESSION=test-* and a running hc on PATH"]
fn two_app_viewers_answer_queries_without_idle_size_theft() {
    assert!(std::env::var("HC_SESSION").unwrap().starts_with("test-"));
    let root = std::path::PathBuf::from(std::env::var_os("XDG_STATE_HOME").unwrap());
    std::fs::create_dir_all(&root).unwrap();
    let core = Core::connect().unwrap();
    let program = format!(
        "stty raw -echo; cat </dev/tty > {0}/received & printf ready; for n in 0 1 2; do \
             while [ ! -e {0}/query$n ]; do sleep 0.02; done; \
             printf '\\033[?2048l\\033[?2048h\\033_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\\033\\\\'; done; wait",
        root.display()
    );
    let result = core
        .call("terminal.run", json!({"argv": ["sh", "-c", program]}))
        .unwrap();
    let t = result["address"].as_str().unwrap();
    let idle = core.attach(t, 80, 24, json!({}), false).unwrap();
    let leader = core.attach(t, 100, 30, json!({}), false).unwrap();
    let capable = core
        .routes
        .lock()
        .unwrap()
        .automatic_input
        .contains(&idle.channel);
    let mut idle_vt = crate::terminal::vt::Vt::new(80, 24);
    let mut leader_vt = crate::terminal::vt::Vt::new(100, 30);
    idle_vt.resize(80, 24, 10, 20);
    leader_vt.resize(100, 30, 10, 20);
    idle_vt.set_core_size_reports(idle.size_control);
    leader_vt.set_core_size_reports(leader.size_control);
    for round in 0..3 {
        std::fs::write(root.join(format!("query{round}")), "").unwrap();
        for (name, viewer, vt, expected) in [
            ("idle", &idle, &mut idle_vt, if capable { 100 } else { 80 }),
            ("leader", &leader, &mut leader_vt, 100),
        ] {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            let mut replies = Vec::new();
            while !replies.windows(3).any(|w| w == b";OK") {
                assert!(
                    std::time::Instant::now() < deadline,
                    "query never reached {name}"
                );
                match viewer.stream.try_recv() {
                    Ok(Stream::Data(bytes)) => {
                        vt.write(&bytes);
                        core.credit(viewer.channel, bytes.len());
                        replies.extend(vt.take_replies());
                    }
                    Ok(Stream::SizeControl { cols, rows, .. }) => vt.resize(cols, rows, 10, 20),
                    Ok(_) => panic!("viewer disconnected"),
                    Err(_) => std::thread::sleep(Duration::from_millis(10)),
                }
            }
            core.automatic_input(viewer.channel, &replies);
            let size = core.call("terminal.get", json!({"terminal": t})).unwrap();
            eprintln!(
                "round {round} {name}: {}x{}, replies {:?}",
                size["cols"],
                size["rows"],
                String::from_utf8_lossy(&replies)
            );
            assert_eq!(size["cols"], expected);
        }
    }
    core.automatic_input(leader.channel, b"done");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let received = std::fs::read(root.join("received")).unwrap_or_default();
        if received.ends_with(b"done") {
            assert_eq!(
                received.windows(3).filter(|w| *w == b";OK").count(),
                3,
                "{received:?}"
            );
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    core.kill(t).unwrap();
}

#[test]
fn early_close_cannot_leave_a_live_subscription() {
    let core = with_test_rpc(|_| Some(Ok(json!({"channel": 1}))));
    core.routes.lock().unwrap().early.insert(
        1,
        vec![Stream::Data(b"tail".to_vec()), Stream::Closed(Value::Null)],
    );
    let (_, events, _) = core.subscribe().unwrap();
    assert!(matches!(events.try_recv(), Ok(Stream::Data(bytes)) if bytes == b"tail"));
    assert!(matches!(events.try_recv(), Ok(Stream::Closed(_))));
    assert!(events.is_closed());
    assert!(!core.routes.lock().unwrap().streams.contains_key(&1));
}

#[test]
fn stream_ids_cannot_wrap_to_the_rpc_channel() {
    let core = with_test_rpc(|_| Some(Ok(json!({"channel": 1u64 << 32}))));
    assert!(core.subscribe().is_err());
    assert!(core.attach("t1", 80, 24, Value::Null, false).is_err());
    assert!(core.routes.lock().unwrap().streams.is_empty());
}
