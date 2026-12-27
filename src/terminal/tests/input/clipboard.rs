#[gpui::test]
fn macos_edit_menu_follows_keyboard_focus(cx: &mut gpui::TestAppContext) {
    use gpui::*;
    use gpui_base::input::{Input, InputState};
    use herdr_shell::action::ShellAction;

    struct Root {
        terminal: Entity<crate::terminal::TerminalView>,
        input: Entity<InputState>,
        plain: FocusHandle,
    }
    impl Render for Root {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .on_action(cx.listener(|this, action: &ShellAction, window, cx| {
                    if crate::platform::macos::dispatch_edit(
                        action,
                        this.terminal.read(cx).owns_keyboard_focus(window, cx),
                        window,
                        cx,
                    ) {
                        return;
                    }
                    this.terminal.update(cx, |terminal, cx| match action.id() {
                        "terminal.copy" => {
                            terminal.copy(cx);
                        }
                        "terminal.paste" => terminal.paste(cx),
                        _ => cx.propagate(),
                    });
                }))
                .child(Input::new(&self.input))
                .child(div().track_focus(&self.plain).h(px(30.)).child("sidebar"))
                .child(div().h(px(150.)).child(self.terminal.clone()))
        }
    }

    let menu_action = |title: &str| {
        crate::platform::macos::menus()
            .into_iter()
            .find(|menu| menu.name == "Edit")
            .unwrap()
            .items
            .into_iter()
            .find_map(|item| match item {
                MenuItem::Action { name, action, .. } if name == title => Some(
                    action
                        .as_any()
                        .downcast_ref::<ShellAction>()
                        .unwrap()
                        .clone(),
                ),
                _ => None,
            })
            .unwrap()
    };
    cx.update(gpui_base::init);
    cx.update(|app| {
        app.bind_keys([
            KeyBinding::new("cmd-v", ShellAction::new("terminal.paste"), None),
            KeyBinding::new("cmd-c", ShellAction::new("terminal.copy"), None),
        ])
    });
    let (root, cx) = cx.add_window_view(|window, cx| Root {
        terminal: cx.new(|cx| {
            let terminal = crate::terminal::TerminalView::attach(
                crate::core::offline(),
                "t1".into(),
                (40, 6),
                cx,
            );
            terminal.grid.borrow_mut().vt.write(b"terminal selection");
            terminal
        }),
        input: cx.new(|cx| InputState::new(window, cx).default_value("field selection")),
        plain: cx.focus_handle(),
    });
    cx.run_until_parked();
    cx.update(|window, app| {
        root.update(app, |root, app| {
            root.terminal.update(app, |terminal, cx| {
                terminal
                    .selection_command(
                        "terminal.select",
                        &serde_json::json!({"at": {"row": 0, "col": 0}, "mode": "line"}),
                        cx,
                    )
                    .unwrap();
            });
            root.input.update(app, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        })
    });
    cx.run_until_parked();

    cx.dispatch_action(menu_action("Copy"));
    cx.run_until_parked();
    cx.update(|_, app| {
        assert_eq!(
            app.read_from_clipboard().unwrap().text().as_deref(),
            Some("field selection")
        )
    });
    cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("pasted\ntext".into())));
    cx.dispatch_action(menu_action("Paste"));
    cx.run_until_parked();
    root.read_with(cx, |root, app| {
        assert_eq!(root.input.read(app).value().as_str(), "pastedtext");
        assert!(
            root.terminal.read(app).typed_at.get().is_none(),
            "paste reached the terminal behind the field"
        );
    });

    for from_menu in [true, false] {
        cx.update(|window, app| {
            root.update(app, |root, app| {
                root.plain.focus(window, app);
                root.terminal
                    .update(app, |terminal, _| terminal.typed_at.set(None));
                app.write_to_clipboard(ClipboardItem::new_string("plain focus paste".into()));
            })
        });
        cx.run_until_parked();
        if from_menu {
            cx.dispatch_action(menu_action("Paste"));
        } else {
            cx.simulate_keystrokes("cmd-v");
        }
        cx.run_until_parked();
        root.read_with(cx, |root, app| {
            assert!(
                root.terminal.read(app).typed_at.get().is_some(),
                "plain focus swallowed paste (menu={from_menu})"
            );
            assert_eq!(root.input.read(app).value().as_str(), "pastedtext");
        });
        if from_menu {
            cx.dispatch_action(menu_action("Copy"));
        } else {
            cx.simulate_keystrokes("cmd-c");
        }
        cx.run_until_parked();
        cx.update(|_, app| {
            assert_eq!(
                app.read_from_clipboard().unwrap().text().as_deref(),
                Some("terminal selection")
            )
        });
    }

    cx.update(|window, app| {
        root.read_with(app, |root, _| root.terminal.clone())
            .update(app, |terminal, cx| {
                terminal.focus_handle().focus(window, cx);
            })
    });
    cx.run_until_parked();
    cx.dispatch_action(menu_action("Copy"));
    cx.run_until_parked();
    cx.update(|_, app| {
        assert_eq!(
            app.read_from_clipboard().unwrap().text().as_deref(),
            Some("terminal selection")
        )
    });
    cx.dispatch_action(menu_action("Paste"));
    cx.run_until_parked();
    root.read_with(cx, |root, app| {
        assert!(
            root.terminal.read(app).typed_at.get().is_some(),
            "focused terminal did not receive paste"
        );
        assert_eq!(root.input.read(app).value().as_str(), "pastedtext");
    });

    cx.update(|window, app| {
        root.read_with(app, |root, _| root.terminal.clone())
            .update(app, |terminal, cx| {
                terminal.typed_at.set(None);
                terminal.open_search(None, window, cx);
            })
    });
    cx.run_until_parked();
    cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("find needle".into())));
    cx.dispatch_action(menu_action("Paste"));
    cx.run_until_parked();
    root.read_with(cx, |root, app| {
        let terminal = root.terminal.read(app);
        assert_eq!(terminal.find.query, "find needle");
        assert!(
            terminal.typed_at.get().is_none(),
            "Find paste reached the terminal"
        );
    });
    cx.update(|window, app| {
        root.read_with(app, |root, _| root.terminal.clone())
            .update(app, |terminal, cx| {
                terminal
                    .find
                    .input
                    .as_ref()
                    .unwrap()
                    .update(cx, |input, cx| input.select_all(window, cx));
            })
    });
    cx.dispatch_action(menu_action("Copy"));
    cx.run_until_parked();
    cx.update(|_, app| {
        assert_eq!(
            app.read_from_clipboard().unwrap().text().as_deref(),
            Some("find needle")
        )
    });
}

#[test]
fn clipboard_tiff_and_bmp_become_png() {
    use crate::terminal::input::transfer::clipboard::paste_image_bytes;
    use gpui::ImageFormat;
    let original = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        2,
        3,
        image::Rgba([12, 34, 56, 255]),
    ));
    for (source, format) in [
        (image::ImageFormat::Tiff, ImageFormat::Tiff),
        (image::ImageFormat::Bmp, ImageFormat::Bmp),
    ] {
        let mut encoded = std::io::Cursor::new(Vec::new());
        original.write_to(&mut encoded, source).unwrap();
        let (format, bytes) = paste_image_bytes(format, encoded.get_ref()).unwrap();
        assert_eq!(format, ImageFormat::Png);
        assert_eq!(
            image::guess_format(&bytes).unwrap(),
            image::ImageFormat::Png
        );
        assert_eq!(
            image::load_from_memory(&bytes).unwrap().to_rgba8(),
            original.to_rgba8()
        );
    }
    assert!(paste_image_bytes(ImageFormat::Tiff, b"broken").is_none());
    let (_, bytes) = paste_image_bytes(ImageFormat::Jpeg, b"unchanged").unwrap();
    assert!(matches!(bytes, std::borrow::Cow::Borrowed(_)));
    assert_eq!(&*bytes, b"unchanged");
}

#[test]
fn a_file_the_core_refuses_is_named_with_its_reason() {
    use crate::terminal::input::transfer::{put_answer, refusal_notice};
    assert_eq!(
        put_answer(br#"{"path":"/tmp/a b.png"}"#, b""),
        Ok("/tmp/a b.png".to_owned())
    );
    let big = br#"{"error":{"hint":"see `hc schema`","kind":"invalid_params","message":"too big to send to studio (16 MB at most)"}}"#;
    let why = put_answer(b"", big).unwrap_err();
    assert_eq!(why, "too big to send to studio (16 MB at most)");
    assert_eq!(
        put_answer(b"", b"no such machine\n"),
        Err("no such machine".to_owned())
    );
    assert_eq!(refusal_notice(&[]), None);
    assert_eq!(
        refusal_notice(&[("clip.mp4".into(), why.clone())]),
        Some(("Couldn't send clip.mp4".into(), why.clone()))
    );
    let two =
        refusal_notice(&[("a.mp4".into(), why.clone()), ("b.mov".into(), why.clone())]).unwrap();
    assert_eq!(two.0, "Couldn't send 2 files");
    assert_eq!(two.1, why);
}

#[test]
#[cfg(not(windows))]
fn a_screenshot_thumbnail_is_staged_where_a_pane_can_read_it() {
    use crate::terminal::input::transfer::{is_temporary_screenshot, stage_temporary_screenshot};
    let scratch = crate::test_home();
    let root = scratch.path();
    let thumbnail = root.join(
        "T/TemporaryItems/NSIRD_screencaptureui_vKTdfp/Screenshot 2026-10-16 at 2.09.54 PM.png",
    );
    std::fs::create_dir_all(thumbnail.parent().unwrap()).unwrap();
    std::fs::write(&thumbnail, b"\x89PNG\r\n\x1a\nrest").unwrap();
    assert!(is_temporary_screenshot(&thumbnail));
    let staged = stage_temporary_screenshot(std::slice::from_ref(&thumbnail)).expect("staged");
    assert_eq!(staged.len(), 1);
    assert!(staged[0].starts_with(std::env::temp_dir().join("herdr-drops")));
    assert_ne!(staged[0], thumbnail);
    assert_eq!(std::fs::read(&staged[0]).unwrap(), b"\x89PNG\r\n\x1a\nrest");
    std::fs::remove_file(&staged[0]).ok();
}

#[test]
#[cfg(not(windows))]
fn other_drops_are_left_alone() {
    use crate::terminal::input::transfer::{is_temporary_screenshot, stage_temporary_screenshot};
    // A saved screenshot is readable by the pane's processes.
    assert!(!is_temporary_screenshot(&std::path::PathBuf::from(
        "/Users/me/Desktop/Screenshot.png"
    )));
    // A look-alike directory, the wrong parent, and a relative path.
    assert!(!is_temporary_screenshot(&std::path::PathBuf::from(
        "/T/TemporaryItems/NSIRDx/a.png"
    )));
    assert!(!is_temporary_screenshot(&std::path::PathBuf::from(
        "/T/Items/NSIRD_screencaptureui_x/a.png"
    )));
    assert!(!is_temporary_screenshot(&std::path::PathBuf::from(
        "TemporaryItems/NSIRD_x/a.png"
    )));
    // One file at a time: a multi-file drop keeps its paths.
    let many = vec![
        std::path::PathBuf::from("/a.png"),
        std::path::PathBuf::from("/b.png"),
    ];
    assert!(stage_temporary_screenshot(&many).is_none());
    // A file that is not an image is not staged either.
    let scratch = crate::test_home();
    let notes = scratch.path().join("T/TemporaryItems/NSIRD_x/notes.txt");
    std::fs::create_dir_all(notes.parent().unwrap()).unwrap();
    std::fs::write(&notes, b"hello").unwrap();
    assert!(stage_temporary_screenshot(std::slice::from_ref(&notes)).is_none());
}

#[test]
fn copied_files_paste_as_files_not_their_bare_path_text() {
    use gpui::{ClipboardEntry, ClipboardItem, ExternalPaths};
    let shot = std::path::PathBuf::from("/Users/me/Library/Application Support/clip/file-1.png");
    let item = ClipboardItem {
        entries: vec![
            ClipboardEntry::ExternalPaths(ExternalPaths(smallvec::smallvec![shot.clone()])),
            ClipboardItem::new_string(shot.to_string_lossy().into_owned())
                .entries
                .remove(0),
        ],
    };
    assert_eq!(
        crate::terminal::input::transfer::clipboard::copied_files(&item),
        Some(vec![shot])
    );
    assert_eq!(
        crate::terminal::input::transfer::clipboard::copied_files(&ClipboardItem::new_string(
            "hello".into()
        )),
        None
    );
}

#[gpui::test]
fn refused_drops_report_to_the_owning_pane(cx: &mut gpui::TestAppContext) {
    use crate::terminal::{TerminalEvent, TerminalView};
    use gpui::AppContext as _;
    let view =
        cx.new(|cx| TerminalView::attach(crate::core::offline(), "other/t1".into(), (40, 5), cx));
    let refused = cx.new(|cx| {
        cx.subscribe(
            &view,
            |seen: &mut Vec<&'static str>, _, event: &TerminalEvent, _| {
                if let TerminalEvent::DropUnavailable(message) = event {
                    seen.push(message);
                }
            },
        )
        .detach();
        Vec::new()
    });
    cx.add_empty_window().update(|window, cx| {
        view.update(cx, |view, cx| {
            let paths = herdr_shell::DraggedPaths {
                paths: vec!["/tmp/item".into()],
                on: Some("remote".into()),
            };
            view.dropped_from_mod(&paths, window, cx);
            view.put_there(vec!["line\nbreak".into()], false, cx);
        });
    });
    cx.update(|cx| {
        let notices = refused.read(cx);
        assert_eq!(notices.len(), 2);
        assert!(notices[0].contains("their own machine"));
        assert!(notices[1].contains("control characters"));
    });
}
