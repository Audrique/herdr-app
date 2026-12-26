use crate::terminal::input::keyboard::key_bytes;
use crate::terminal::vt::Vt;
use gpui::{KeyDownEvent, Keystroke, Modifiers};

/// A key as the OS hands it over: "shift-;" with what it typed (":"), as
/// GPUI reports it on Linux and macOS.
fn press(spec: &str, typed: Option<&str>) -> KeyDownEvent {
    let mut parts: Vec<&str> = spec.split('-').collect();
    let key = parts.pop().unwrap_or_default();
    let key = if key.is_empty() { "-" } else { key };
    let has = |m: &str| parts.contains(&m);
    KeyDownEvent {
        keystroke: Keystroke {
            modifiers: Modifiers {
                control: has("ctrl"),
                alt: has("alt"),
                shift: has("shift"),
                platform: has("cmd"),
                function: false,
            },
            key: key.into(),
            key_char: typed.map(str::to_owned),
            #[cfg(target_os = "macos")]
            unshifted_key: None,
            #[cfg(target_os = "macos")]
            option_side: None,
        },
        is_held: false,
        prefer_character_input: false,
    }
}

#[test]
fn synthetic_keys_follow_the_terminal_keyboard_mode() {
    for (setup, ctrl_b, shift_1, left) in [
        (
            b"".as_slice(),
            b"\x02".as_slice(),
            b"!".as_slice(),
            b"\x1b[D".as_slice(),
        ),
        (b"\x1b[>1u", b"\x1b[98;5u", b"!", b"\x1b[D"),
        (b"\x1b[>9u", b"\x1b[98;5u", b"\x1b[49;2u", b"\x1b[D"),
        (b"\x1b[?1h", b"\x02", b"!", b"\x1bOD"),
    ] {
        let mut vt = Vt::new(20, 3);
        vt.write(setup);
        for (spec, expected) in [("ctrl-b", ctrl_b), ("shift-1", shift_1), ("left", left)] {
            let event = crate::terminal::input::keyboard::synthetic_key(spec).unwrap();
            assert_eq!(
                crate::terminal::input::keyboard::key_bytes_with_alt_override(
                    &mut vt, &event, true
                )
                .as_deref(),
                Some(expected),
                "{spec}, setup={setup:?}"
            );
        }
    }
    for spec in ["ctrl-frobnicate", "ctrl-b ctrl-b", "b->text", ""] {
        assert!(
            crate::terminal::input::keyboard::synthetic_key(spec)
                .unwrap_err()
                .contains("unknown terminal key")
        );
    }
}

#[test]
#[cfg(target_os = "macos")]
fn synthetic_alt_keys_stay_alt_regardless_of_option_setting() {
    use crate::terminal::input::keyboard::key_bytes_with_alt_override;
    use gpui_macos::OptionAsAlt;
    let _guard = OPTION_AS_ALT_TEST_LOCK.lock().unwrap();
    let event = crate::terminal::input::keyboard::synthetic_key("alt-b").unwrap();
    for option in [
        OptionAsAlt::Left,
        OptionAsAlt::Right,
        OptionAsAlt::Both,
        OptionAsAlt::None,
    ] {
        gpui_macos::set_option_as_alt(Some(option));
        let mut vt = Vt::new(20, 3);
        assert_eq!(
            key_bytes_with_alt_override(&mut vt, &event, true).unwrap(),
            b"\x1bb",
            "{option:?}"
        );
        vt.write(b"\x1b[>1u");
        assert_eq!(
            key_bytes_with_alt_override(&mut vt, &event, true).unwrap(),
            b"\x1b[98;3u",
            "{option:?}"
        );
        if option == OptionAsAlt::None {
            assert_eq!(
                key_bytes(&mut vt, &press("alt-b", Some("∫"))).unwrap(),
                "∫".as_bytes()
            );
        }
    }
}

#[test]
fn synthetic_keys_follow_win32_input_mode() {
    let mut vt = Vt::new(20, 3);
    vt.write(b"\x1b[?9001h");
    let enter = crate::terminal::input::keyboard::synthetic_key("shift-enter").unwrap();
    assert_eq!(
        crate::terminal::input::keyboard::key_bytes_with_alt_override(&mut vt, &enter, true)
            .unwrap(),
        b"\x1b[13;28;13;1;16;1_\x1b[13;28;13;0;16;1_"
    );
    vt.write(b"\x1b[>1u");
    assert_eq!(
        crate::terminal::input::keyboard::key_bytes_with_alt_override(&mut vt, &enter, true)
            .unwrap(),
        b"\x1b[13;2u"
    );
}

#[test]
fn ctrl_v_clipboard_text_follows_platform_paste_convention() {
    let mut vt = Vt::new(20, 3);
    assert_eq!(
        crate::terminal::input::transfer::clipboard::paste_image_fallback(&mut vt, None).unwrap(),
        b"\x16"
    );
    for bracketed in [false, true] {
        vt.write(if bracketed {
            b"\x1b[?2004h"
        } else {
            b"\x1b[?2004l"
        });
        let bytes = crate::terminal::input::transfer::clipboard::paste_image_fallback(
            &mut vt,
            Some("paste-probe"),
        )
        .unwrap();
        let expected = if cfg!(windows) {
            vt.paste_bytes("paste-probe")
        } else {
            vec![0x16]
        };
        assert_eq!(bytes, expected);
    }
}

#[cfg(target_os = "macos")]
static OPTION_AS_ALT_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
#[cfg(target_os = "macos")]
fn option_as_alt_encodes_legacy_and_kitty_shortcuts() {
    let _guard = OPTION_AS_ALT_TEST_LOCK.lock().unwrap();
    gpui_macos::set_option_as_alt(Some(gpui_macos::OptionAsAlt::Both));
    let mut vt = Vt::new(20, 3);
    for (key, text, bytes) in [
        ("alt-p", "p", b"\x1bp"),
        ("alt-e", "e", b"\x1be"),
        ("alt-b", "b", b"\x1bb"),
    ] {
        assert_eq!(key_bytes(&mut vt, &press(key, Some(text))).unwrap(), bytes);
    }
    vt.write(b"\x1b[>1u");
    assert_eq!(
        key_bytes(&mut vt, &press("alt-e", Some("e"))).unwrap(),
        b"\x1b[101;3u"
    );
    vt.write(b"\x1b[<u");
    gpui_macos::set_option_as_alt(Some(gpui_macos::OptionAsAlt::None));
    assert_eq!(
        key_bytes(&mut vt, &press("alt-p", Some("π"))).unwrap(),
        "π".as_bytes()
    );
    for setup in [b"".as_slice(), b"\x1b[>1u"] {
        let mut vt = Vt::new(20, 3);
        vt.write(setup);
        for (key, text) in [
            ("alt-shift-2", "@"),
            ("alt-l", "@"),
            ("alt-5", "["),
            ("alt-6", "]"),
            ("alt-7", "|"),
            ("alt-8", "{"),
            ("alt-9", "}"),
            ("alt-shift-7", "\\"),
            ("alt-n", "~"),
        ] {
            assert_eq!(
                key_bytes(&mut vt, &press(key, Some(text))).unwrap(),
                text.as_bytes(),
                "{key}, mode={setup:?}"
            );
        }
        assert_eq!(
            key_bytes(&mut vt, &press("alt-left", None)).unwrap(),
            b"\x1b[1;3D"
        );
    }
}

#[test]
#[cfg(target_os = "macos")]
fn option_sides_encode_shortcuts_and_native_text() {
    use gpui::OptionSide;
    use gpui_macos::OptionAsAlt;
    let _guard = OPTION_AS_ALT_TEST_LOCK.lock().unwrap();
    for setting in [OptionAsAlt::Left, OptionAsAlt::Right] {
        gpui_macos::set_option_as_alt(Some(setting));
        for side in [OptionSide::Left, OptionSide::Right, OptionSide::Both] {
            let as_alt = side == OptionSide::Both
                || matches!(
                    (setting, side),
                    (OptionAsAlt::Left, OptionSide::Left) | (OptionAsAlt::Right, OptionSide::Right)
                );
            for kitty in [false, true] {
                let mut vt = Vt::new(20, 3);
                if kitty {
                    vt.write(b"\x1b[>1u");
                }
                for native in ["π", "@"] {
                    let mut event = press("alt-p", Some(if as_alt { "p" } else { native }));
                    event.keystroke.option_side = Some(side);
                    let expected = if as_alt {
                        if kitty {
                            b"\x1b[112;3u".as_slice()
                        } else {
                            b"\x1bp".as_slice()
                        }
                    } else {
                        native.as_bytes()
                    };
                    assert_eq!(key_bytes(&mut vt, &event).unwrap(), expected);
                    // Shortcut-prefix replay must retain the original Option side.
                    let mut replay = event.clone();
                    replay.prefer_character_input = true;
                    assert_eq!(key_bytes(&mut vt, &replay).unwrap(), expected);
                }
                let mut arrow = press("alt-left", None);
                arrow.keystroke.option_side = Some(side);
                assert_eq!(key_bytes(&mut vt, &arrow).unwrap(), b"\x1b[1;3D");
            }
        }
    }
    gpui_macos::set_option_as_alt(Some(OptionAsAlt::None));
}

#[test]
fn replayed_shortcut_prefixes_keep_terminal_encoding() {
    let modes: [(&[u8], &[u8], &[u8]); 6] = [
        (b"", b"\x0b", b"a"),
        (b"\x1b[>1u", b"\x1b[107;5u", b"a"),
        (b"\x1b[>9u", b"\x1b[107;5u", b"\x1b[97u"),
        (b"\x1b[?9001h", b"\x0b", b"a"),
        (b"\x1b[?9001h\x1b[>1u", b"\x1b[107;5u", b"a"),
        (b"\x1b[?9001h\x1b[>9u", b"\x1b[107;5u", b"\x1b[97u"),
    ];
    for (setup, control_k, letter_a) in modes {
        let mut vt = Vt::new(20, 3);
        vt.write(setup);
        // replay_pending_input clones the original keystroke and sets
        // prefer_character_input, even for non-character shortcuts.
        for (spec, text, expected) in [
            ("ctrl-k", None, control_k),
            ("ctrl-k", Some("k"), control_k),
            ("a", Some("a"), letter_a),
        ] {
            let mut replay = press(spec, text);
            replay.prefer_character_input = true;
            assert_eq!(
                key_bytes(&mut vt, &replay).as_deref(),
                Some(expected),
                "{spec}"
            );
        }
    }
}

/// Every row is what Ghostty sends for that key in that mode. A change in
/// how we describe keys to libghostty shows up here, not in someone's
/// editor.
#[test]
fn keys_send_what_ghostty_sends() {
    #[cfg(target_os = "macos")]
    let _guard = OPTION_AS_ALT_TEST_LOCK.lock().unwrap();
    #[cfg(target_os = "macos")]
    gpui_macos::set_option_as_alt(Some(gpui_macos::OptionAsAlt::None));
    // Herdr keeps native Option text on macOS (libghostty's default
    // option-as-alt=false); other platforms prefix an unconsumed Alt.
    const ALT_B: &[u8] = if cfg!(target_os = "macos") {
        b"b"
    } else {
        b"\x1bb"
    };
    const KITTY_ALT_B: &[u8] = if cfg!(target_os = "macos") {
        b"b"
    } else {
        b"\x1b[98;3u"
    };
    // Key, typed, plain, Kitty disambiguate (>1u), Kitty report-all (>9u).
    type KeyCase<'a> = (&'a str, Option<&'a str>, &'a [u8], &'a [u8], &'a [u8]);
    const KEYS: &[KeyCase<'_>] = &[
        ("a", Some("a"), b"a", b"a", b"\x1b[97u"),
        ("shift-a", Some("A"), b"A", b"A", b"\x1b[97;2u"),
        ("shift-;", Some(":"), b":", b":", b"\x1b[59;2u"),
        ("shift-:", Some(":"), b":", b":", b"\x1b[59;2u"),
        ("shift-1", Some("!"), b"!", b"!", b"\x1b[49;2u"),
        ("space", Some(" "), b" ", b" ", b"\x1b[32u"),
        ("ctrl-c", None, b"\x03", b"\x1b[99;5u", b"\x1b[99;5u"),
        ("ctrl-[", None, b"\x1b", b"\x1b[91;5u", b"\x1b[91;5u"),
        // GPUI strips Shift from punctuation; control text is absent.
        ("ctrl-_", None, b"\x1f", b"\x1b[45;6u", b"\x1b[45;6u"),
        ("ctrl--", None, b"\x1f", b"\x1b[45;5u", b"\x1b[45;5u"),
        // Also accept backends that retain the physical minus and Shift.
        ("ctrl-shift--", None, b"\x1f", b"\x1b[45;6u", b"\x1b[45;6u"),
        ("ctrl-/", None, b"\x1f", b"\x1b[47;5u", b"\x1b[47;5u"),
        ("ctrl-i", None, b"\t", b"\x1b[105;5u", b"\x1b[105;5u"),
        ("ctrl-m", None, b"\r", b"\x1b[109;5u", b"\x1b[109;5u"),
        ("ctrl-]", None, b"\x1d", b"\x1b[93;5u", b"\x1b[93;5u"),
        ("ctrl-\\", None, b"\x1c", b"\x1b[92;5u", b"\x1b[92;5u"),
        ("ctrl-space", None, b"\x00", b"\x1b[32;5u", b"\x1b[32;5u"),
        ("alt-b", Some("b"), ALT_B, KITTY_ALT_B, b"\x1b[98;3u"),
        (
            "alt-b",
            Some("∫"),
            "∫".as_bytes(),
            "∫".as_bytes(),
            b"\x1b[98;3u",
        ),
        (
            "alt-s",
            Some("\u{df}"),
            "\u{df}".as_bytes(),
            "\u{df}".as_bytes(),
            b"\x1b[115;3u",
        ),
        ("escape", None, b"\x1b", b"\x1b[27u", b"\x1b[27u"),
        ("enter", None, b"\r", b"\r", b"\x1b[13u"),
        (
            "shift-enter",
            None,
            b"\x1b[27;2;13~",
            b"\x1b[13;2u",
            b"\x1b[13;2u",
        ),
        ("tab", None, b"\t", b"\t", b"\x1b[9u"),
        ("shift-tab", None, b"\x1b[Z", b"\x1b[9;2u", b"\x1b[9;2u"),
        ("backspace", None, b"\x7f", b"\x7f", b"\x1b[127u"),
        ("up", None, b"\x1b[A", b"\x1b[A", b"\x1b[A"),
        ("ctrl-left", None, b"\x1b[1;5D", b"\x1b[1;5D", b"\x1b[1;5D"),
        ("f1", None, b"\x1bOP", b"\x1b[P", b"\x1b[P"),
        ("f5", None, b"\x1b[15~", b"\x1b[15~", b"\x1b[15~"),
    ];
    let modes: [(&str, &[u8]); 3] = [
        ("plain", b""),
        ("kitty >1u", b"\x1b[>1u"),
        ("kitty >9u", b"\x1b[>9u"),
    ];
    let mut wrong = Vec::new();
    for (m, (name, setup)) in modes.iter().enumerate() {
        for (spec, typed, plain, dis, all) in KEYS {
            let mut vt = Vt::new(20, 3);
            vt.write(setup);
            let want: &[u8] = [*plain, *dis, *all][m];
            let got = key_bytes(&mut vt, &press(spec, *typed)).unwrap_or_default();
            if got != want {
                wrong.push(format!(
                    "{name:10} {spec:12} sent {:?}, Ghostty sends {:?}",
                    String::from_utf8_lossy(&got),
                    String::from_utf8_lossy(want)
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn minus_control_aliases_respect_modify_other_keys() {
    for (spec, typed, modified) in [
        ("ctrl--", None, b"\x1b[27;5;45~".as_slice()),
        ("ctrl--", Some("-"), b"\x1b[27;5;45~"),
        ("ctrl-_", None, b"\x1b[27;6;95~"),
        ("ctrl-_", Some("_"), b"\x1b[27;6;95~"),
        ("ctrl-shift--", None, b"\x1b[27;6;95~"),
        ("ctrl-shift--", Some("_"), b"\x1b[27;6;95~"),
    ] {
        for (setup, expected) in [
            (b"".as_slice(), b"\x1f".as_slice()),
            (b"\x1b[>4;1m", b"\x1f"),
            (b"\x1b[>4;2m", modified),
            (b"\x1b[>4;2m\x1b[>4;0m", b"\x1f"),
        ] {
            let mut vt = Vt::new(20, 3);
            vt.write(setup);
            assert_eq!(
                key_bytes(&mut vt, &press(spec, typed)).as_deref(),
                Some(expected),
                "{spec}, typed={typed:?}, setup={setup:?}"
            );
        }
    }
}

#[test]
fn control_aliases_respect_modify_other_keys() {
    for (setup, expected) in [
        (b"".as_slice(), [b"\x1b".as_slice(), b"\t", b"\r"]),
        (
            b"\x1b[>4;2m".as_slice(),
            [
                b"\x1b[27;5;91~".as_slice(),
                b"\x1b[27;5;105~",
                b"\x1b[27;5;109~",
            ],
        ),
        (
            b"\x1b[>4;2m\x1b[>4;0m".as_slice(),
            [b"\x1b".as_slice(), b"\t", b"\r"],
        ),
        (b"\x1b[>4;1m".as_slice(), [b"\x1b".as_slice(), b"\t", b"\r"]),
        (
            b"\x1b[>1u".as_slice(),
            [b"\x1b[91;5u".as_slice(), b"\x1b[105;5u", b"\x1b[109;5u"],
        ),
        (
            b"\x1b[>4;2m\x1b[>1u".as_slice(),
            [b"\x1b[91;5u".as_slice(), b"\x1b[105;5u", b"\x1b[109;5u"],
        ),
    ] {
        let mut vt = Vt::new(20, 3);
        vt.write(setup);
        for (spec, want) in ["ctrl-[", "ctrl-i", "ctrl-m"].into_iter().zip(expected) {
            assert_eq!(
                key_bytes(&mut vt, &press(spec, None)).as_deref(),
                Some(want),
                "{spec}, setup={setup:?}"
            );
        }
    }
}

/// Without Kitty, Windows' ConPTY drops Shift+Enter as Ghostty sends it;
/// a win32-input-mode request (even split across reads) sends modified
/// Enter as a native key event instead.
#[test]
fn enter_with_a_modifier_goes_as_a_windows_key_event_when_the_program_asks() {
    let mut vt = Vt::new(20, 3);
    let send =
        |vt: &mut Vt, spec| String::from_utf8(key_bytes(vt, &press(spec, None)).unwrap()).unwrap();
    assert_eq!(send(&mut vt, "shift-enter"), "\x1b[27;2;13~");
    vt.write(b"\x1b[?90");
    vt.write(b"01h");
    assert_eq!(
        send(&mut vt, "shift-enter"),
        "\x1b[13;28;13;1;16;1_\x1b[13;28;13;0;16;1_"
    );
    assert_eq!(
        send(&mut vt, "ctrl-enter"),
        "\x1b[13;28;10;1;8;1_\x1b[13;28;10;0;8;1_"
    );
    assert_eq!(send(&mut vt, "enter"), "\r");
    vt.write(b"\x1b[?9001l");
    assert_eq!(send(&mut vt, "shift-enter"), "\x1b[27;2;13~");
}

#[test]
fn escape_keeps_the_next_key_separate_in_each_keyboard_mode() {
    for flags in [0, 1, 9] {
        for win32 in [false, true] {
            let mut vt = Vt::new(20, 3);
            if win32 {
                vt.write(b"\x1b[?9001h");
            }
            vt.write(format!("\x1b[>{flags}u").as_bytes());
            let escape: &[u8] = if flags != 0 {
                b"\x1b[27u".as_slice()
            } else if win32 {
                b"\x1b[27;1;27;1;0;1_\x1b[27;1;27;0;0;1_"
            } else {
                b"\x1b"
            };
            for (next, text, expected) in [
                (
                    "ctrl-c",
                    None,
                    if flags == 0 {
                        b"\x03".as_slice()
                    } else {
                        b"\x1b[99;5u"
                    },
                ),
                (
                    "ctrl-c",
                    Some("c"),
                    if flags == 0 {
                        b"\x03".as_slice()
                    } else {
                        b"\x1b[99;5u"
                    },
                ),
                (
                    "a",
                    Some("a"),
                    if flags & 8 == 0 {
                        b"a".as_slice()
                    } else {
                        b"\x1b[97u"
                    },
                ),
                (
                    "space",
                    Some(" "),
                    if flags & 8 == 0 {
                        b" ".as_slice()
                    } else {
                        b"\x1b[32u"
                    },
                ),
                ("escape", None, escape),
            ] {
                assert_eq!(
                    key_bytes(&mut vt, &press("escape", None)).as_deref(),
                    Some(escape),
                    "flags={flags}, win32={win32}"
                );
                assert_eq!(
                    key_bytes(&mut vt, &press(next, text)).as_deref(),
                    Some(expected),
                    "flags={flags}, win32={win32}, {next}"
                );
            }
            vt.write(b"\x1b[<u");
            let restored = if win32 {
                b"\x1b[27;1;27;1;0;1_\x1b[27;1;27;0;0;1_".as_slice()
            } else {
                b"\x1b"
            };
            assert_eq!(
                key_bytes(&mut vt, &press("escape", None)).as_deref(),
                Some(restored)
            );
            vt.write(b"\x1b[?9001l");
            assert_eq!(key_bytes(&mut vt, &press("escape", None)).unwrap(), b"\x1b");
        }
    }
    let mut vt = Vt::new(20, 3);
    vt.write(b"\x1b[?9001h");
    for (spec, held) in [("shift-escape", 16), ("ctrl-escape", 8), ("alt-escape", 2)] {
        let expected = format!("\x1b[27;1;27;1;{held};1_\x1b[27;1;27;0;{held};1_");
        assert_eq!(
            key_bytes(&mut vt, &press(spec, None)).unwrap(),
            expected.as_bytes()
        );
    }
}

#[test]
fn kitty_input_takes_precedence_over_win32() {
    for flags in 1..=31 {
        for win32_first in [false, true] {
            let mut vt = Vt::new(20, 3);
            if win32_first {
                vt.write(b"\x1b[?9001h");
            }
            vt.write(format!("\x1b[>{flags}u").as_bytes());
            if !win32_first {
                vt.write(b"\x1b[?9001h");
            }
            for (spec, expected) in [
                ("escape", b"\x1b[27u".as_slice()),
                ("shift-enter", b"\x1b[13;2u".as_slice()),
                ("ctrl-enter", b"\x1b[13;5u"),
                ("alt-enter", b"\x1b[13;3u"),
            ] {
                assert_eq!(
                    key_bytes(&mut vt, &press(spec, None)).as_deref(),
                    Some(expected),
                    "flags={flags}, win32_first={win32_first}, {spec}"
                );
            }
        }
    }
}

#[test]
fn kitty_input_tracks_terminal_mode_changes() {
    let mut vt = Vt::new(20, 3);
    vt.write(b"\x1b[?9001h");
    let win32 = b"\x1b[13;28;13;1;16;1_\x1b[13;28;13;0;16;1_".as_slice();
    let kitty = b"\x1b[13;2u".as_slice();
    for (output, expected) in [
        (b"\x1b[>5u".as_slice(), kitty),
        (b"\x1b[>0u", win32),
        (b"\x1b[<u", kitty),
        (b"\x1b[<u", win32),
        (b"\x1b[=0;1u\x1b[=5;1u\x1b[?9001h", kitty),
        (b"\x1b[?1049h", win32),
        (b"\x1b[?1049l", kitty),
        (b"\x1b[=0;1u", win32),
    ] {
        vt.write(output);
        assert_eq!(
            key_bytes(&mut vt, &press("shift-enter", None)).as_deref(),
            Some(expected),
            "output={output:?}"
        );
    }
}
