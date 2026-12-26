#[gpui::test]
fn terminal_release_ends_window_text_selection(cx: &mut gpui::TestAppContext) {
    use gpui::*;
    use gpui_base::{TextSelectionLayer, TextView, TextViewState};

    struct Root {
        terminal: Entity<crate::terminal::TerminalView>,
        text: Entity<TextViewState>,
    }
    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .flex()
                .flex_col()
                .w(px(400.))
                .child(TextSelectionLayer)
                .child(div().w_full().h(px(100.)).child(self.terminal.clone()))
                // Separate mod roots install layers on both sides of the terminal.
                .child(TextSelectionLayer)
                .child(TextView::new(&self.text).scrollable(false).selectable(true))
                .child(TextSelectionLayer)
        }
    }
    cx.update(gpui_base::init);
    let (root, cx) = cx.add_window_view(|_, cx| Root {
        terminal: cx.new(|cx| {
            crate::terminal::TerminalView::attach(crate::core::offline(), "t1".into(), (40, 5), cx)
        }),
        text: cx
            .new(|cx| TextViewState::markdown("Move the pointer over this selectable text.", cx)),
    });
    cx.run_until_parked();
    let terminal = point(px(50.), px(50.));
    let (start, end) = root.read_with(cx, |root, cx| {
        let bounds = root.text.read(cx).bounds();
        assert!(bounds.size.height > px(0.));
        (
            point(bounds.left() + px(2.), bounds.top() + px(10.)),
            point(bounds.left() + px(150.), bounds.top() + px(10.)),
        )
    });
    for _ in 0..2 {
        cx.simulate_mouse_down(terminal, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(terminal, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(start, None, Modifiers::default());
        cx.simulate_mouse_move(end, None, Modifiers::default());
        assert!(
            root.read_with(cx, |root, cx| root.text.read(cx).selected_text())
                .is_empty()
        );

        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        assert!(
            !root
                .read_with(cx, |root, cx| root.text.read(cx).selected_text())
                .is_empty()
        );
    }
}

#[gpui::test]
fn shift_click_extends_a_mouse_selection(cx: &mut gpui::TestAppContext) {
    use gpui::*;

    struct Root(Entity<crate::terminal::TerminalView>);
    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(self.0.clone())
        }
    }
    cx.update(gpui_base::init);
    let (root, cx) = cx.add_window_view(|_, cx| {
        Root(cx.new(|cx| {
            let terminal = crate::terminal::TerminalView::attach(
                crate::core::offline(),
                "t1".into(),
                (40, 5),
                cx,
            );
            terminal
                .grid
                .borrow_mut()
                .vt
                .write(b"alpha beta gamma\r\nsecond row here\r\nthird row");
            terminal
        }))
    });
    cx.run_until_parked();
    let at = |cx: &mut gpui::VisualTestContext, col: f32, row: f32| {
        root.read_with(cx, |root, cx| {
            let g = root.0.read(cx).grid.borrow();
            point(
                g.origin.x + g.cell.width * (col + 0.25),
                g.origin.y + g.cell.height * (row + 0.5),
            )
        })
    };
    let selected = |cx: &mut gpui::VisualTestContext| {
        root.read_with(cx, |root, cx| {
            root.0.read(cx).grid.borrow().vt.selection_text()
        })
    };
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };

    // A drag takes a cell once the pointer passes its middle.
    let (from, to) = (at(cx, 6., 0.), at(cx, 9.5, 0.));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    assert_eq!(selected(cx).as_deref(), Some("beta"));

    let far = at(cx, 5., 1.);
    cx.simulate_mouse_down(far, MouseButton::Left, shift);
    cx.simulate_mouse_up(far, MouseButton::Left, shift);
    assert_eq!(
        selected(cx).as_deref(),
        Some("beta gamma\nsecond"),
        "Shift+click keeps the start and moves the end"
    );

    // In a program that tracks the mouse, Shift keeps the click Herdr's and still extends.
    root.update(cx, |root, cx| {
        root.0.update(cx, |t, _| {
            t.grid.borrow_mut().vt.write(b"\x1b[?1000h\x1b[?1006h")
        })
    });
    let back = at(cx, 0., 0.);
    cx.simulate_mouse_down(back, MouseButton::Left, shift);
    cx.simulate_mouse_up(back, MouseButton::Left, shift);
    assert_eq!(
        selected(cx).as_deref(),
        Some("alpha b"),
        "clicking before the start reverses it"
    );

    // A plain click still starts over.
    root.update(cx, |root, cx| {
        root.0.update(cx, |t, _| {
            t.grid.borrow_mut().vt.write(b"\x1b[?1000l\x1b[?1006l")
        })
    });
    cx.simulate_mouse_down(far, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(far, MouseButton::Left, Modifiers::default());
    assert_eq!(selected(cx), None);

    let click = |cx: &mut gpui::VisualTestContext, pos, modifiers| {
        cx.simulate_mouse_down(pos, MouseButton::Left, modifiers);
        cx.simulate_mouse_up(pos, MouseButton::Left, modifiers);
    };
    click(cx, from, Modifiers::default());
    click(cx, from, Modifiers::default());
    assert_eq!(selected(cx).as_deref(), Some("beta"));
    click(cx, far, shift);
    assert_eq!(selected(cx).as_deref(), Some("beta gamma\nsecond"));
    click(cx, from, Modifiers::default());
    assert_eq!(
        selected(cx),
        None,
        "the Shift+click ended the earlier click sequence"
    );

    root.update(cx, |root, cx| {
        root.0.update(cx, |t, _| {
            t.grid.borrow_mut().vt.write(b"\x1b[?1000h\x1b[?1006h")
        })
    });
    for (click_count, expected) in [(1, None), (2, Some("gamma")), (3, Some("alpha beta gamma"))] {
        let position = at(cx, 13., 0.);
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: shift,
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers: shift,
            click_count,
        });
        assert_eq!(
            selected(cx).as_deref(),
            expected,
            "Shift+click count {click_count} with mouse tracking"
        );
    }
}

#[gpui::test]
fn keyboard_selection_copies_through_the_existing_clipboard(cx: &mut gpui::TestAppContext) {
    use gpui::*;
    let terminal = cx.new(|cx| {
        crate::terminal::TerminalView::attach(crate::core::offline(), "t1".into(), (20, 3), cx)
    });
    terminal.update(cx, |terminal, cx| {
        terminal
            .grid
            .borrow_mut()
            .vt
            .write(b"hello world\r\nsecond line");
        cx.write_to_clipboard(ClipboardItem::new_string("untouched".into()));
        terminal
            .selection_command(
                "terminal.select",
                &serde_json::json!({"at": {"row": 0, "col": 1}, "mode": "line"}),
                cx,
            )
            .unwrap();
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("untouched")
        );
        #[cfg(target_os = "linux")]
        assert_eq!(
            cx.read_from_primary().unwrap().text().as_deref(),
            Some("hello world")
        );
        assert!(terminal.copy(cx));
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("hello world")
        );
        terminal
            .selection_command("terminal.clear_selection", &serde_json::json!({}), cx)
            .unwrap();
        assert!(!terminal.copy(cx));
        assert!(
            terminal
                .selection_command(
                    "terminal.adjust_selection",
                    &serde_json::json!({"direction": "left"}),
                    cx
                )
                .is_err()
        );
        for at in [
            serde_json::json!({"row": -1, "col": 0}),
            serde_json::json!({"row": 0.5, "col": 0}),
            serde_json::json!("viewport"),
        ] {
            assert!(
                terminal
                    .selection_command("terminal.select", &serde_json::json!({"at": at}), cx)
                    .is_err()
            );
        }
        terminal
            .selection_command("terminal.select", &serde_json::json!({"at": "cursor"}), cx)
            .unwrap();
        let selection = terminal.selection().unwrap();
        assert_eq!(
            selection.start,
            crate::terminal::vt::CellPosition { row: 1, col: 11 }
        );
        assert_eq!(selection.end, selection.start);

        let at = serde_json::json!({"row": 0, "col": 6});
        let to = serde_json::json!({"row": 1, "col": 5});
        terminal
            .selection_command(
                "terminal.select",
                &serde_json::json!({"at": at, "to": to}),
                cx,
            )
            .unwrap();
        let expected = crate::terminal::vt::SelectionPositions {
            start: crate::terminal::vt::CellPosition { row: 0, col: 6 },
            end: crate::terminal::vt::CellPosition { row: 1, col: 5 },
        };
        assert_eq!(terminal.selection(), Some(expected));
        for to in [
            serde_json::json!({"row": -1, "col": 0}),
            serde_json::json!({"row": 0.5, "col": 0}),
            serde_json::json!("cursor"),
        ] {
            assert!(
                terminal
                    .selection_command("terminal.select", &serde_json::json!({"to": to}), cx)
                    .is_err()
            );
            assert_eq!(terminal.selection(), Some(expected));
        }
        assert!(terminal.copy(cx));
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("world\nsecond")
        );
    });
}

#[gpui::test]
fn select_all_waits_for_copy_and_typing_clears_it(cx: &mut gpui::TestAppContext) {
    use gpui::*;

    let terminal = cx.new(|cx| {
        crate::terminal::TerminalView::attach(crate::core::offline(), "t1".into(), (20, 3), cx)
    });
    let (_, cx) = cx.add_window_view(|_, _| gpui::Empty);
    cx.update(|window, app| {
        app.write_to_clipboard(ClipboardItem::new_string("untouched".into()));
        terminal.update(app, |terminal, cx| {
            terminal.grid.borrow_mut().vt.write(b"history\r\nscreen");
            terminal.select_all(cx);
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().as_deref(),
                Some("untouched")
            );
            assert!(terminal.copy(cx));
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().as_deref(),
                Some("history\nscreen")
            );
            terminal.clear_selection(cx);
            assert!(!terminal.copy(cx));
            terminal.select_all(cx);
            terminal.key_down(
                &KeyDownEvent {
                    keystroke: Keystroke::parse("x").unwrap(),
                    is_held: false,
                    prefer_character_input: false,
                },
                window,
                cx,
            );
            assert_eq!(terminal.grid.borrow().vt.selection_text(), None);
        });
    });
}

#[test]
fn selection_autoscroll_only_runs_outside_the_grid_and_caps_speed() {
    use crate::terminal::input::selection::selection_scroll_lines as lines;
    assert_eq!(lines(0.0, 20.0, 40), 0);
    assert_eq!(lines(799.0, 20.0, 40), 0);
    assert_eq!(lines(-1.0, 20.0, 40), -1);
    assert_eq!(lines(800.0, 20.0, 40), 1);
    assert_eq!(lines(-41.0, 20.0, 40), -3);
    assert_eq!(lines(841.0, 20.0, 40), 3);
    assert_eq!(lines(-10_000.0, 20.0, 40), -5);
    assert_eq!(lines(10_000.0, 20.0, 40), 5);
}

#[gpui::test]
fn copy_on_select_can_be_turned_off(cx: &mut gpui::TestAppContext) {
    use gpui::*;

    struct Root(Entity<crate::terminal::TerminalView>);
    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(400.)).h(px(100.)).child(self.0.clone())
        }
    }
    cx.update(gpui_base::init);
    let original = crate::workspace::settings::get();
    let (root, cx) = cx.add_window_view(|_, cx| {
        Root(cx.new(|cx| {
            crate::terminal::TerminalView::attach(crate::core::offline(), "t1".into(), (40, 5), cx)
        }))
    });
    cx.run_until_parked();

    let drag = |root: &Entity<Root>, cx: &mut VisualTestContext| {
        root.update(cx, |root, cx| {
            root.0.update(cx, |terminal, cx| {
                #[cfg(target_os = "linux")]
                let primary = cx.read_from_primary().and_then(|item| item.text());
                terminal.start_selection(point(px(1.), px(1.)), false, cx);
                terminal.drag_selection(
                    &MouseMoveEvent {
                        position: point(px(16.), px(1.)),
                        pressed_button: Some(MouseButton::Left),
                        ..Default::default()
                    },
                    cx,
                );
                #[cfg(target_os = "linux")]
                assert_eq!(cx.read_from_primary().and_then(|item| item.text()), primary);
                terminal.finish_selection(Some(point(px(31.), px(1.))), cx);
                assert!(terminal.selection_drag.is_none());
            });
        });
        cx.run_until_parked();
    };
    root.update(cx, |root, cx| {
        root.0.update(cx, |terminal, _| {
            terminal.grid.borrow_mut().vt.write(b"hello")
        });
    });

    let mut settings = (*original).clone();
    settings.copy_on_select = false;
    crate::workspace::settings::set(settings);
    cx.update(|_, app| {
        app.write_to_clipboard(ClipboardItem::new_string("unchanged".into()));
        #[cfg(target_os = "linux")]
        app.write_to_primary(ClipboardItem::new_string("primary unchanged".into()));
    });
    drag(&root, cx);
    #[cfg(target_os = "linux")]
    let selected = root.read_with(cx, |root, cx| {
        root.0.read_with(cx, |terminal, _| {
            terminal.grid.borrow().vt.selection_text().unwrap()
        })
    });
    cx.update(|_, app| {
        assert_eq!(
            app.read_from_clipboard().unwrap().text().as_deref(),
            Some("unchanged")
        );
        #[cfg(target_os = "linux")]
        assert_eq!(
            app.read_from_primary().unwrap().text().as_deref(),
            Some(selected.as_str())
        );
    });
    let selected = root.update(cx, |root, cx| {
        root.0.update(cx, |terminal, cx| {
            let selected = terminal.grid.borrow().vt.selection_text().unwrap();
            assert!(!selected.is_empty());
            assert!(terminal.copy(cx));
            selected
        })
    });
    cx.update(|_, app| {
        assert_eq!(
            app.read_from_clipboard().unwrap().text().as_deref(),
            Some(selected.as_str())
        );
        #[cfg(target_os = "linux")]
        assert_eq!(
            app.read_from_primary().unwrap().text().as_deref(),
            Some(selected.as_str())
        );
        app.write_to_clipboard(ClipboardItem::new_string("unchanged".into()));
    });

    let mut settings = (*original).clone();
    settings.copy_on_select = true;
    crate::workspace::settings::set(settings);
    drag(&root, cx);
    let selected = root.read_with(cx, |root, cx| {
        root.0.read_with(cx, |terminal, _| {
            terminal.grid.borrow().vt.selection_text().unwrap()
        })
    });
    assert!(!selected.is_empty());
    cx.update(|_, app| {
        assert_eq!(
            app.read_from_clipboard().unwrap().text().as_deref(),
            Some(selected.as_str())
        );
    });
    crate::workspace::settings::set((*original).clone());
}

#[gpui::test]
fn a_click_the_program_takes_ends_the_selection(cx: &mut gpui::TestAppContext) {
    use gpui::*;

    struct Root(Entity<crate::terminal::TerminalView>);
    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(400.)).h(px(100.)).child(self.0.clone())
        }
    }
    cx.update(gpui_base::init);
    let (root, cx) = cx.add_window_view(|_, cx| {
        Root(cx.new(|cx| {
            crate::terminal::TerminalView::attach(crate::core::offline(), "t1".into(), (40, 5), cx)
        }))
    });
    cx.run_until_parked();
    let terminal = root.read_with(cx, |root, _| root.0.clone());
    terminal.update(cx, |t, _| {
        let mut g = t.grid.borrow_mut();
        // The program tracks the mouse, and a Shift+drag selected some text.
        g.vt.write(b"\x1b[?1000hold text");
        g.vt.select(
            crate::terminal::vt::Select::Press,
            (0, 0),
            (0., 5.),
            10.,
            60.,
        );
        g.vt.select(
            crate::terminal::vt::Select::Drag,
            (2, 0),
            (25., 5.),
            10.,
            60.,
        );
        g.vt.select(
            crate::terminal::vt::Select::Release,
            (2, 0),
            (25., 5.),
            10.,
            60.,
        );
        assert!(g.vt.mouse_tracking());
        assert!(g.vt.selection_text().is_some());
    });
    cx.simulate_mouse_down(
        point(px(50.), px(50.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_up(
        point(px(50.), px(50.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    assert_eq!(
        terminal.read_with(cx, |t, _| t.grid.borrow().vt.selection_text()),
        None
    );
}

#[gpui::test]
fn hiding_a_pane_ends_its_drag_and_cancels_autoscroll(cx: &mut gpui::TestAppContext) {
    use crate::terminal::TerminalView;
    use gpui::*;
    use std::time::Duration;

    let terminal =
        cx.new(|cx| TerminalView::attach(crate::core::offline(), "t1".into(), (40, 5), cx));
    terminal.update(cx, |view, cx| {
        view.grid.borrow_mut().vt.write(b"remote output");
        view.select_all(cx);
        view.start_selection(point(px(20.), px(10.)), true, cx);
        assert!(view.selection_drag.is_some());
        // This pane was not painted in the current window frame.
        view.shown_in.set(u64::MAX);
    });
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(50));
    cx.run_until_parked();
    terminal.read_with(cx, |view, _| {
        assert!(view.selection_drag.is_none());
        assert!(view.selection().is_none());
    });
}
