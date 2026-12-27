#[gpui::test]
fn each_terminal_keeps_its_find_bar_inside_its_own_pane(cx: &mut gpui::TestAppContext) {
    use gpui::*;

    struct Root {
        first: Entity<crate::terminal::TerminalView>,
        second: Entity<crate::terminal::TerminalView>,
    }
    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .flex()
                .size_full()
                .child(div().w(px(320.0)).h(px(150.0)).child(self.first.clone()))
                .child(div().w(px(320.0)).h(px(150.0)).child(self.second.clone()))
        }
    }

    cx.update(gpui_base::init);
    let (root, cx) = cx.add_window_view(|_, cx| Root {
        first: cx.new(|cx| {
            let terminal = crate::terminal::TerminalView::attach(
                crate::core::offline(),
                "t1".into(),
                (32, 6),
                cx,
            );
            terminal.grid.borrow_mut().vt.write(b"alpha result");
            terminal
        }),
        second: cx.new(|cx| {
            let terminal = crate::terminal::TerminalView::attach(
                crate::core::offline(),
                "t2".into(),
                (32, 6),
                cx,
            );
            terminal.grid.borrow_mut().vt.write(b"beta result");
            terminal
        }),
    });
    cx.run_until_parked();

    cx.update(|window, app| {
        root.update(app, |root, app| {
            root.first
                .update(app, |terminal, cx| terminal.open_search(None, window, cx));
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("a l p h a");
    cx.run_until_parked();
    assert!(cx.debug_bounds("find-bar").is_some());
    root.read_with(cx, |root, cx| {
        assert!(root.first.read(cx).find.is_open());
        assert!(!root.second.read(cx).find.is_open());
        assert_eq!(root.first.read(cx).find.query, "alpha");
    });

    cx.update(|window, app| {
        root.update(app, |root, app| {
            root.second
                .update(app, |terminal, cx| terminal.open_search(None, window, cx));
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("b e t a");
    cx.run_until_parked();
    assert!(cx.debug_bounds("find-bar").is_some());
    root.read_with(cx, |root, cx| {
        assert!(root.first.read(cx).find.is_open());
        assert!(root.second.read(cx).find.is_open());
        assert_eq!(root.first.read(cx).find.query, "alpha");
        assert_eq!(root.second.read(cx).find.query, "beta");
    });
}

#[gpui::test]
fn find_input_does_not_type_into_terminal_and_escape_closes_it(cx: &mut gpui::TestAppContext) {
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
                (40, 6),
                cx,
            );
            terminal.grid.borrow_mut().vt.write(b"needle appears here");
            terminal
        }))
    });
    cx.run_until_parked();

    cx.update(|window, app| {
        root.update(app, |root, app| {
            root.0
                .update(app, |terminal, cx| terminal.open_search(None, window, cx));
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("n e e d l e enter");
    cx.run_until_parked();
    root.read_with(cx, |root, cx| {
        let terminal = root.0.read(cx);
        assert_eq!(terminal.find.query, "needle");
        let frame = terminal.grid.borrow_mut().vt.frame();
        let text: String = frame.rows[0]
            .iter()
            .map(|cell| cell.text.as_str())
            .collect();
        assert!(
            text.starts_with("needle appears here"),
            "search input leaked into the shell: {text:?}"
        );
    });

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    root.read_with(cx, |root, cx| assert!(!root.0.read(cx).find.is_open()));
}

#[gpui::test]
fn closing_find_discards_queued_input_before_it_can_restart_highlights(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::*;
    cx.update(gpui_base::init);
    let terminal = cx.new(|cx| {
        crate::terminal::TerminalView::attach(crate::core::offline(), "t1".into(), (40, 6), cx)
    });
    let (_, cx) = cx.add_window_view(|_, _| gpui::Empty);
    cx.update(|window, app| {
        terminal.update(app, |view, cx| {
            view.grid.borrow_mut().vt.write(b"needle in viewport");
            view.open_search(None, window, cx);
            view.find.input.as_ref().unwrap().update(cx, |state, cx| {
                state.set_value("needle", window, cx);
                cx.emit(gpui_base::input::InputEvent::Change);
            });
            view.close_search(window, cx);
        });
    });
    cx.run_until_parked();
    terminal.read_with(cx, |view, _| {
        let mut grid = view.grid.borrow_mut();
        for _ in 0..10 {
            grid.vt.progress_search();
        }
        assert!(grid.vt.frame().search_spans.is_empty());
        assert_eq!(grid.vt.search_progress().total, 0);
    });
}

#[gpui::test]
fn reconnect_keeps_find_searching_the_new_terminal(cx: &mut gpui::TestAppContext) {
    use gpui::*;

    cx.update(gpui_base::init);
    let terminal = cx.new(|cx| {
        crate::terminal::TerminalView::attach(crate::core::offline(), "t1".into(), (40, 6), cx)
    });
    let (_, cx) = cx.add_window_view(|_, _| gpui::Empty);
    cx.update(|window, app| {
        terminal.update(app, |terminal, cx| {
            terminal.open_search(None, window, cx);
            terminal.find.query = "needle".into();
            terminal.reattach(crate::core::offline(), cx);
            let mut grid = terminal.grid.borrow_mut();
            grid.vt.write(b"replayed needle\r\n");
            for _ in 0..1000 {
                grid.vt.progress_search();
                if grid.vt.search_progress().complete {
                    break;
                }
            }
            assert!(grid.vt.search_progress().complete);
            assert_eq!(grid.vt.search_progress().total, 1);
            assert_eq!(grid.vt.frame().search_spans.len(), 1);
            grid.vt.start_search("replayed");
            for _ in 0..1000 {
                grid.vt.progress_search();
                if grid.vt.search_progress().complete {
                    break;
                }
            }
            assert_eq!(
                grid.vt.search_progress().total,
                1,
                "query edits must keep working after reconnect"
            );
        })
    });
}

#[gpui::test]
fn shipped_clipboard_aliases_edit_find_without_terminal_input(cx: &mut gpui::TestAppContext) {
    use gpui::*;

    struct Root(Entity<crate::terminal::TerminalView>);
    impl Render for Root {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .key_context("Herdr")
                .size_full()
                .on_action(
                    cx.listener(|this, action: &herdr_shell::action::ShellAction, _, cx| {
                        match action.id() {
                            "terminal.paste" => {
                                this.0.update(cx, |terminal, cx| terminal.paste(cx))
                            }
                            "terminal.copy" => {
                                this.0.update(cx, |terminal, cx| terminal.copy(cx));
                            }
                            _ => cx.propagate(),
                        }
                    }),
                )
                .child(self.0.clone())
        }
    }

    cx.update(gpui_base::init);
    let bindings = cx
        .read(|app| crate::keys::parse(crate::keys::DEFAULTS, app))
        .expect("shipped keys parse");
    cx.update(|app| crate::keys::install(bindings, app));
    let (root, cx) = cx.add_window_view(|_, cx| {
        Root(cx.new(|cx| {
            crate::terminal::TerminalView::attach(crate::core::offline(), "t1".into(), (40, 6), cx)
        }))
    });
    cx.run_until_parked();
    let aliases: &[(&str, &str)] = if cfg!(target_os = "macos") {
        &[("cmd-v", "cmd-c")]
    } else {
        &[
            ("ctrl-shift-v", "ctrl-shift-c"),
            ("shift-insert", "ctrl-insert"),
        ]
    };
    for &(paste, copy) in aliases {
        cx.update(|window, app| {
            root.update(app, |root, app| {
                root.0
                    .update(app, |terminal, cx| terminal.open_search(None, window, cx));
            });
            app.write_to_clipboard(ClipboardItem::new_string("needle".into()));
        });
        cx.run_until_parked();
        cx.simulate_keystrokes(paste);
        cx.run_until_parked();
        root.read_with(cx, |root, cx| {
            let terminal = root.0.read(cx);
            assert_eq!(terminal.find.query, "needle", "{paste}");
            assert!(
                terminal.typed_at.get().is_none(),
                "{paste} sent terminal input"
            );
        });
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-a"
        } else {
            "ctrl-a"
        });
        cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("unchanged".into())));
        cx.simulate_keystrokes(copy);
        cx.run_until_parked();
        cx.update(|_, app| {
            assert_eq!(
                app.read_from_clipboard().unwrap().text().as_deref(),
                Some("needle"),
                "{copy}"
            )
        });
        root.read_with(cx, |root, cx| {
            assert!(
                root.0.read(cx).typed_at.get().is_none(),
                "{copy} sent terminal input"
            )
        });
    }
}

#[gpui::test]
fn reopening_the_find_bar_selects_the_kept_query(cx: &mut gpui::TestAppContext) {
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
                (40, 6),
                cx,
            );
            terminal.grid.borrow_mut().vt.write(b"needle appears here");
            terminal
        }))
    });
    cx.run_until_parked();

    cx.update(|window, app| {
        root.update(app, |root, app| {
            root.0
                .update(app, |terminal, cx| terminal.open_search(None, window, cx));
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("n e e d l e");
    cx.run_until_parked();
    root.read_with(cx, |root, cx| {
        assert_eq!(root.0.read(cx).find.query, "needle")
    });

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    root.read_with(cx, |root, cx| assert!(!root.0.read(cx).find.is_open()));

    // The kept query comes back selected, so typing replaces it instead
    // of appending to the stale needle.
    cx.update(|window, app| {
        root.update(app, |root, app| {
            root.0
                .update(app, |terminal, cx| terminal.open_search(None, window, cx));
        });
    });
    cx.run_until_parked();
    root.read_with(cx, |root, cx| {
        let terminal = root.0.read(cx);
        assert!(terminal.find.is_open());
        assert_eq!(terminal.find.query, "needle");
        let input = terminal.find.input.as_ref().unwrap().read(cx);
        assert_eq!(input.selected_range(), 0.."needle".len());
    });
    cx.simulate_keystrokes("x y z");
    cx.run_until_parked();
    root.read_with(cx, |root, cx| assert_eq!(root.0.read(cx).find.query, "xyz"));
}

#[gpui::test]
fn find_bar_chevrons_step_older_up_and_newer_down(cx: &mut gpui::TestAppContext) {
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
                .write(b"old alpha\r\nbetween\r\nnew alpha");
            terminal
        }))
    });
    cx.run_until_parked();

    cx.update(|window, app| {
        root.update(app, |root, app| {
            root.0
                .update(app, |terminal, cx| terminal.open_search(None, window, cx));
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("a l p h a");
    cx.run_until_parked();

    let click = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
        let at = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is laid out"))
            .center();
        cx.simulate_mouse_move(at, None, Modifiers::default());
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    };
    let selected_row = |cx: &mut gpui::VisualTestContext| {
        root.read_with(cx, |root, cx| {
            root.0
                .read(cx)
                .grid
                .borrow_mut()
                .vt
                .frame()
                .search_spans
                .iter()
                .filter(|span| span.selected)
                .map(|span| span.row)
                .collect::<Vec<_>>()
        })
    };

    click(cx, "find-up");
    assert_eq!(
        selected_row(cx),
        vec![2],
        "the newest match, at the bottom, is selected first"
    );
    click(cx, "find-up");
    assert_eq!(
        selected_row(cx),
        vec![0],
        "the second press up is the older match"
    );
    click(cx, "find-down");
    assert_eq!(selected_row(cx), vec![2]);
}

#[gpui::test]
fn input_methods_follow_keyboard_focus_while_the_find_bar_is_open(cx: &mut gpui::TestAppContext) {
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
            crate::terminal::TerminalView::attach(crate::core::offline(), "t1".into(), (40, 6), cx)
        }))
    });
    cx.run_until_parked();

    cx.update(|window, app| {
        root.update(app, |root, app| {
            root.0.update(app, |terminal, cx| {
                terminal.open_search(None, window, cx);
                gpui::EntityInputHandler::replace_text_in_range(terminal, None, "leak", window, cx);
                gpui::EntityInputHandler::replace_and_mark_text_in_range(
                    terminal, None, "leak", None, window, cx,
                );
            });
        });
    });
    root.read_with(cx, |root, cx| {
        let terminal = root.0.read(cx);
        assert!(
            terminal.typed_at.get().is_none(),
            "text reached the program while the find field held the keys"
        );
        assert!(
            terminal.grid.borrow().marked.is_none(),
            "composition previewed while the find field held the keys"
        );
    });

    // The terminal canvas was clicked: the terminal root (not the find
    // field) owns keyboard focus, so text input methods reach the program
    // while the bar stays open.
    cx.update(|window, app| {
        root.update(app, |root, app| {
            root.0.update(app, |terminal, cx| {
                terminal.focus.focus(window, cx);
                gpui::EntityInputHandler::replace_text_in_range(
                    terminal, None, "typed", window, cx,
                );
            });
        });
    });
    root.read_with(cx, |root, cx| {
        let terminal = root.0.read(cx);
        assert!(terminal.find.is_open());
        assert!(
            terminal.typed_at.get().is_some(),
            "text did not reach the program once the terminal held the keys"
        );
    });
}

#[gpui::test]
fn typing_reaches_the_program_while_the_find_bar_is_open(cx: &mut gpui::TestAppContext) {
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
            crate::terminal::TerminalView::attach(crate::core::offline(), "t1".into(), (40, 6), cx)
        }))
    });
    cx.run_until_parked();

    cx.update(|window, app| {
        root.update(app, |root, app| {
            root.0
                .update(app, |terminal, cx| terminal.open_search(None, window, cx));
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("l s");
    cx.run_until_parked();
    root.read_with(cx, |root, cx| {
        let terminal = root.0.read(cx);
        assert_eq!(terminal.find.query, "ls");
        assert!(
            terminal.typed_at.get().is_none(),
            "keystrokes reached the program while the find field held the keys"
        );
    });

    cx.update(|window, app| {
        root.update(app, |root, app| {
            root.0
                .update(app, |terminal, cx| terminal.focus.focus(window, cx));
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("l s");
    cx.run_until_parked();
    root.read_with(cx, |root, cx| {
        let terminal = root.0.read(cx);
        assert!(terminal.find.is_open());
        assert!(
            terminal.typed_at.get().is_some(),
            "keystrokes did not reach the program once the terminal held the keys"
        );
    });

    cx.update(|_, app| {
        root.update(app, |root, app| {
            root.0
                .update(app, |terminal, _| terminal.typed_at.set(None));
        })
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    root.read_with(cx, |root, cx| {
        let terminal = root.0.read(cx);
        assert!(
            terminal.find.is_open(),
            "terminal Escape must not close Find"
        );
        assert!(
            terminal.typed_at.get().is_some(),
            "Escape must reach the program"
        );
    });
}

#[gpui::test]
fn shipped_find_binding_opens_search_but_ctrl_f_reaches_the_program(cx: &mut gpui::TestAppContext) {
    use gpui::*;

    struct Root(Entity<crate::terminal::TerminalView>);
    impl Render for Root {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .key_context("Herdr")
                .size_full()
                .on_action(cx.listener(
                    |this, action: &herdr_shell::action::ShellAction, window, cx| {
                        if action.id() == "terminal.search" {
                            this.0
                                .update(cx, |terminal, cx| terminal.open_search(None, window, cx));
                        } else {
                            cx.propagate();
                        }
                    },
                ))
                .child(self.0.clone())
        }
    }

    cx.update(gpui_base::init);
    let bindings = cx
        .read(|app| crate::keys::parse(crate::keys::DEFAULTS, app))
        .expect("shipped keys parse");
    cx.update(|app| crate::keys::install(bindings, app));
    let (root, cx) = cx.add_window_view(|_, cx| {
        Root(cx.new(|cx| {
            crate::terminal::TerminalView::attach(crate::core::offline(), "t1".into(), (40, 6), cx)
        }))
    });
    cx.run_until_parked();
    cx.update(|window, app| {
        root.update(app, |root, app| {
            root.0
                .update(app, |terminal, cx| terminal.focus.focus(window, cx));
        });
    });

    cx.simulate_keystrokes("ctrl-f");
    cx.run_until_parked();
    root.read_with(cx, |root, cx| {
        let terminal = root.0.read(cx);
        assert!(!terminal.find.is_open());
        assert!(
            terminal.typed_at.get().is_some(),
            "Ctrl+F must reach the program"
        );
    });
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-f"
    } else {
        "ctrl-shift-f"
    });
    cx.run_until_parked();
    root.read_with(cx, |root, cx| assert!(root.0.read(cx).find.is_open()));
    assert!(cx.debug_bounds("find-bar").is_some());
}
