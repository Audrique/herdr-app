use serde_json::{Value, json};

#[test]
fn output_turns_preserve_bytes_budget_and_close_order() {
    use crate::core::Stream;
    use std::time::Duration;

    let (tx, rx) = async_channel::unbounded();
    let payload: Vec<u8> = (0..50_000).map(|n| n as u8).collect();
    for (i, chunk) in payload.chunks(997).enumerate() {
        if i == 1 {
            tx.try_send(Stream::SizeControl {
                cols: 90,
                rows: 24,
                leads: true,
            })
            .unwrap();
        }
        tx.try_send(Stream::Data(chunk.to_vec())).unwrap();
    }
    tx.try_send(Stream::Closed(json!({"reason": "exited"})))
        .unwrap();
    drop(tx);
    let first = rx.try_recv().unwrap();
    let mut turn = crate::terminal::connection::output::output_turn(first, &rx, Duration::ZERO);
    let Some(Stream::Data(first)) = turn.next() else {
        panic!("missing first frame")
    };
    assert!(
        turn.next().is_none(),
        "an expired turn must leave queued data for later"
    );
    let mut received = first;
    let mut ended = false;
    while let Ok(first) = rx.try_recv() {
        for item in
            crate::terminal::connection::output::output_turn(first, &rx, Duration::from_secs(1))
        {
            match item {
                Stream::Data(bytes) => {
                    assert!(!ended, "data overtook the close event");
                    received.extend_from_slice(&bytes);
                }
                Stream::Closed(why) => {
                    assert_eq!(why["reason"], "exited");
                    assert_eq!(received, payload);
                    ended = true;
                }
                Stream::SizeControl {
                    cols: 90,
                    rows: 24,
                    leads: true,
                } => assert_eq!(received.len(), 997),
                Stream::SizeControl { .. } => panic!("unexpected geometry"),
                Stream::Lost => panic!("unexpected lost connection"),
            }
        }
    }
    assert!(ended);
    assert!(rx.is_closed() && rx.is_empty());
}

#[gpui::test]
fn attach_errors_do_not_announce_a_terminal_exit(cx: &mut gpui::TestAppContext) {
    use gpui::*;
    let view = cx.new(|cx| {
        crate::terminal::TerminalView::attach(
            crate::core::offline(),
            "remote/t1".into(),
            (40, 5),
            cx,
        )
    });
    let ends = cx.new(|cx| {
        cx.subscribe(
            &view,
            |count: &mut usize, _, event: &crate::terminal::TerminalEvent, _| {
                if matches!(event, crate::terminal::TerminalEvent::Ended) {
                    *count += 1;
                }
            },
        )
        .detach();
        0usize
    });
    cx.run_until_parked();
    for kind in ["not_found", "unavailable", "permission_denied"] {
        view.update(cx, |view, cx| {
            let error = crate::core::RpcError(
                json!({ "message": "attach failed", "data": { "kind": kind } }),
            );
            view.attached(Err(error.into()), (40, 5), cx);
        });
        cx.run_until_parked();
        assert_eq!(ends.read_with(cx, |count, _| *count), 0, "{kind}");
    }
    view.update(cx, |view, cx| {
        let error = crate::core::RpcError(
            json!({ "message": "program finished", "data": { "kind": "finished" } }),
        );
        view.attached(Err(error.into()), (40, 5), cx);
    });
    cx.run_until_parked();
    assert_eq!(ends.read_with(cx, |count, _| *count), 1);
}

#[gpui::test]
fn terminal_attaches_only_after_its_first_fit(cx: &mut gpui::TestAppContext) {
    use gpui::*;

    let terminal = cx.new(|cx| {
        crate::terminal::TerminalView::attach(crate::core::offline(), "t1".into(), (120, 40), cx)
    });
    cx.run_until_parked();
    terminal.read_with(cx, |terminal, _| {
        assert!(!terminal.lost, "must not contact the core before layout")
    });
    terminal.update(cx, |terminal, _| {
        terminal.fit(114, 30, size(px(8.), px(18.)), 1.)
    });
    cx.run_until_parked();
    terminal.read_with(cx, |terminal, _| {
        assert!(terminal.lost, "the fitted pane must attempt to attach");
        assert_eq!(terminal.dimensions(), (114, 30));
    });
}

#[gpui::test]
fn an_unpainted_terminal_attaches_at_its_creation_deadline(cx: &mut gpui::TestAppContext) {
    use gpui::*;

    let terminal = cx.new(|cx| {
        crate::terminal::TerminalView::attach(crate::core::offline(), "t1".into(), (120, 40), cx)
    });
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(99));
    cx.run_until_parked();
    terminal.read_with(cx, |terminal, _| assert!(!terminal.lost));
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(1));
    cx.run_until_parked();
    terminal.read_with(cx, |terminal, _| {
        assert!(terminal.lost, "an unpainted view must not wait forever");
        assert_eq!(terminal.dimensions(), (120, 40));
    });
}

#[gpui::test]
fn fit_and_claim_keep_the_stream_grid_until_the_core_confirms(cx: &mut gpui::TestAppContext) {
    use crate::terminal::TerminalView;
    use gpui::*;

    let terminal =
        cx.new(|cx| TerminalView::attach(crate::core::offline(), "t1".into(), (120, 40), cx));
    let (_tx, stream) = async_channel::unbounded();
    terminal.update(cx, |terminal, cx| {
        terminal.fit(114, 30, size(px(8.), px(18.)), 1.);
        let attached = crate::core::Attached {
            channel: 7,
            stream,
            terminal: Value::Null,
            size_control: true,
        };
        assert!(terminal.attached(Ok(attached), (120, 40), cx).is_some());

        terminal.ingest(
            [crate::core::Stream::SizeControl {
                cols: 88,
                rows: 24,
                leads: false,
            }],
            cx,
        );
        assert!(terminal.grid.borrow().show_fit());
        terminal.fit(110, 30, size(px(8.), px(18.)), 1.5);
        terminal.grid.borrow().request_fit();
        assert_eq!(terminal.dimensions(), (88, 24));
        assert_eq!(terminal.grid.borrow().vt_cell, (12, 27));
        assert!(terminal.grid.borrow().show_fit());

        terminal.ingest(
            [crate::core::Stream::SizeControl {
                cols: 88,
                rows: 24,
                leads: true,
            }],
            cx,
        );
        assert_eq!(terminal.dimensions(), (88, 24));
        assert!(!terminal.grid.borrow().show_fit());
        terminal.ingest(
            [crate::core::Stream::SizeControl {
                cols: 110,
                rows: 30,
                leads: true,
            }],
            cx,
        );
        assert_eq!(terminal.dimensions(), (110, 30));
    });
}

#[gpui::test]
fn terminal_discards_replay_for_an_outdated_pane_size(cx: &mut gpui::TestAppContext) {
    use gpui::*;

    let terminal = cx.new(|cx| {
        crate::terminal::TerminalView::attach(crate::core::offline(), "t1".into(), (120, 40), cx)
    });
    let (tx, rx) = async_channel::unbounded();
    terminal.update(cx, |terminal, cx| {
        terminal.fit(114, 30, size(px(8.), px(18.)), 1.);
        let attached = crate::core::Attached {
            channel: 7,
            stream: rx,
            terminal: json!({"title": "outdated replay"}),
            size_control: false,
        };
        assert!(terminal.attached(Ok(attached), (120, 40), cx).is_none());
        assert!(terminal.grid.borrow().channel.is_none());
        assert_ne!(terminal.title, "outdated replay");
        assert!(
            tx.is_closed(),
            "the wrong-sized replay must not be consumed"
        );
    });
}

#[test]
fn programs_are_told_the_cell_in_device_pixels() {
    let cell = gpui::size(gpui::px(8.4), gpui::px(21.5));
    assert_eq!(crate::terminal::grid::device_cell(cell, 1.0), (8, 22));
    assert_eq!(crate::terminal::grid::device_cell(cell, 2.0), (17, 43));
    assert_eq!(
        crate::terminal::grid::device_cell(gpui::size(gpui::px(0.0), gpui::px(0.0)), 2.0),
        (1, 1)
    );
    assert_eq!(
        crate::terminal::grid::display_update(&mut None, &crate::terminal::vt::theme(), (17, 43))
            .unwrap()["cell"],
        serde_json::json!([17, 43])
    );
}

#[test]
fn theme_changes_update_core_facts_without_resizing() {
    use crate::terminal::vt::{Rgb, theme};
    let mut theme = theme();
    let cell = (9, 18);
    let mut told = None;
    let first = crate::terminal::grid::display_update(&mut told, &theme, cell).unwrap();
    assert_eq!(first["cell"], serde_json::json!([9, 18]));
    assert!(crate::terminal::grid::display_update(&mut told, &theme, cell).is_none());

    for background in [Rgb(255, 255, 255), Rgb(23, 25, 29)] {
        theme.bg = background;
        let update = crate::terminal::grid::display_update(&mut told, &theme, cell)
            .expect("a theme-only change must reach the core");
        assert_eq!(
            update["bg"],
            format!(
                "#{:02x}{:02x}{:02x}",
                background.0, background.1, background.2
            )
        );
        assert_eq!(update["cell"], first["cell"]);
        assert!(crate::terminal::grid::display_update(&mut told, &theme, cell).is_none());
    }

    theme.fg = Rgb(1, 2, 3);
    assert_eq!(
        crate::terminal::grid::display_update(&mut told, &theme, cell).unwrap()["fg"],
        "#010203"
    );
    theme.cursor = Rgb(4, 5, 6);
    assert_eq!(
        crate::terminal::grid::display_update(&mut told, &theme, cell).unwrap()["cursor"],
        "#040506"
    );
    assert_eq!(
        crate::terminal::grid::display_update(&mut told, &theme, (17, 43)).unwrap()["cell"],
        serde_json::json!([17, 43])
    );
    theme.selection_bg = Rgb(7, 8, 9);
    assert!(
        crate::terminal::grid::display_update(&mut told, &theme, (17, 43)).is_none(),
        "local selection colors are not core display facts"
    );
}

#[gpui::test]
fn flush_output_clock_notifies_pending_terminals_before_the_33ms_timer(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::*;
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;

    let terminal = cx.new(|cx| {
        crate::terminal::TerminalView::attach(crate::core::offline(), "t1".into(), (40, 5), cx)
    });
    let notifies = Rc::new(Cell::new(0usize));
    let _sub = cx.update(|cx| {
        cx.observe(&terminal, {
            let notifies = notifies.clone();
            move |_, _| {
                notifies.set(notifies.get() + 1);
            }
        })
    });
    cx.run_until_parked();
    notifies.set(0);

    terminal.update(cx, |terminal, cx| {
        terminal.mark_shown();
        assert!(terminal.ingest(
            [crate::core::Stream::Data(b"hello output\r\n".to_vec())],
            cx
        ));
    });
    assert_eq!(
        notifies.get(),
        0,
        "output clock batches notifications until 33ms elapses"
    );

    cx.update(crate::terminal::flush_output_clock);
    cx.run_until_parked();
    assert_eq!(
        notifies.get(),
        1,
        "flushing output clock must notify immediately before 33ms"
    );

    cx.executor().advance_clock(Duration::from_millis(33));
    cx.run_until_parked();
    assert_eq!(
        notifies.get(),
        1,
        "subsequent 33ms tick must not emit a duplicate notification"
    );
}
