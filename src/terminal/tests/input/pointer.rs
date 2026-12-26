use crate::terminal::input::pointer::track_mouse_button;
use crate::terminal::vt::Vt;
use ghostty_sys::{
    GHOSTTY_MOUSE_ACTION_MOTION, GHOSTTY_MOUSE_ACTION_PRESS, GHOSTTY_MOUSE_ACTION_RELEASE,
};
use gpui::Modifiers;

#[gpui::test]
fn terminal_pointer_input_prioritizes_wheel_and_button_responses(cx: &mut gpui::TestAppContext) {
    use crate::terminal::*;

    cx.update(gpui_base::init);
    let (terminal, cx) = cx.add_window_view(|_, cx| {
        TerminalView::attach(crate::core::offline(), "t1".into(), (40, 20), cx)
    });
    terminal.update_in(cx, |terminal, window, cx| {
        terminal.grid.borrow_mut().channel = Some(7);
        let pos = point(px(27.), px(27.));
        let wheel = ScrollEvent {
            position: pos,
            delta: ScrollDelta::Lines(point(0., 4.)),
            ..Default::default()
        };
        terminal.scroll(&wheel, window, cx);
        assert!(
            terminal.typed_at.get().is_none(),
            "scrollback is local to the app"
        );

        terminal.grid.borrow_mut().vt.write(b"\x1b[?1049h");
        terminal.scroll(&wheel, window, cx);
        assert!(
            terminal.typed_at.replace(None).is_some(),
            "wheel sent arrow keys to the program"
        );

        terminal
            .grid
            .borrow_mut()
            .vt
            .write(b"\x1b[?1003h\x1b[?1006h");
        terminal.scroll(&wheel, window, cx);
        assert!(
            terminal.typed_at.replace(None).is_some(),
            "wheel sent mouse input to the program"
        );

        let mods = Modifiers::default();
        let left = Some(MouseButton::Left);
        assert!(terminal.mouse(GHOSTTY_MOUSE_ACTION_MOTION, None, pos, mods));
        assert!(
            terminal.typed_at.get().is_none(),
            "hover should keep normal output pacing"
        );
        assert!(terminal.mouse(GHOSTTY_MOUSE_ACTION_PRESS, left, pos, mods));
        assert!(terminal.typed_at.replace(None).is_some());
        let hover = point(px(36.), px(36.));
        assert!(terminal.mouse(GHOSTTY_MOUSE_ACTION_MOTION, None, hover, mods));
        assert!(
            terminal.typed_at.get().is_none(),
            "an earlier press should not turn hover into a drag"
        );
        let drag = point(px(45.), px(45.));
        assert!(terminal.mouse(GHOSTTY_MOUSE_ACTION_MOTION, left, drag, mods));
        assert!(terminal.typed_at.replace(None).is_some());
        assert!(terminal.mouse(GHOSTTY_MOUSE_ACTION_RELEASE, left, drag, mods));
        assert!(terminal.typed_at.replace(None).is_some());

        terminal.grid.borrow_mut().channel = None;
        terminal.scroll(&wheel, window, cx);
        assert!(
            terminal.typed_at.get().is_none(),
            "a detached pane sends nothing"
        );
    });
}

#[test]
fn mouse_buttons_only_follow_the_pane_that_took_each_press() {
    use crate::terminal::*;
    let mut buttons = Vec::new();
    let left = Some(MouseButton::Left);
    let right = Some(MouseButton::Right);
    assert!(track_mouse_button(
        &mut buttons,
        GHOSTTY_MOUSE_ACTION_MOTION,
        None
    ));
    assert!(!track_mouse_button(
        &mut buttons,
        GHOSTTY_MOUSE_ACTION_MOTION,
        left
    ));
    assert!(!track_mouse_button(
        &mut buttons,
        GHOSTTY_MOUSE_ACTION_RELEASE,
        left
    ));
    assert!(track_mouse_button(
        &mut buttons,
        GHOSTTY_MOUSE_ACTION_PRESS,
        left
    ));
    assert!(track_mouse_button(
        &mut buttons,
        GHOSTTY_MOUSE_ACTION_MOTION,
        left
    ));
    assert!(!track_mouse_button(
        &mut buttons,
        GHOSTTY_MOUSE_ACTION_RELEASE,
        right
    ));
    assert_eq!(buttons, vec![MouseButton::Left]);
    assert!(track_mouse_button(
        &mut buttons,
        GHOSTTY_MOUSE_ACTION_PRESS,
        right
    ));
    assert!(track_mouse_button(
        &mut buttons,
        GHOSTTY_MOUSE_ACTION_RELEASE,
        right
    ));
    assert_eq!(buttons, vec![MouseButton::Left]);
    assert!(!track_mouse_button(
        &mut buttons,
        GHOSTTY_MOUSE_ACTION_MOTION,
        right
    ));
    assert!(track_mouse_button(
        &mut buttons,
        GHOSTTY_MOUSE_ACTION_RELEASE,
        left
    ));
    assert!(buttons.is_empty());
    assert!(!track_mouse_button(
        &mut buttons,
        GHOSTTY_MOUSE_ACTION_MOTION,
        left
    ));
    assert!(!track_mouse_button(
        &mut buttons,
        GHOSTTY_MOUSE_ACTION_RELEASE,
        left
    ));
    assert!(track_mouse_button(
        &mut buttons,
        GHOSTTY_MOUSE_ACTION_MOTION,
        None
    ));
}

#[test]
fn mouse_modifiers_reach_clicks_drags_and_wheels_in_each_encoding() {
    use ghostty_sys::*;
    let cell = (10.0, 20.0);
    for mode in [0, 1005, 1006, 1015, 1016] {
        for (mods, bits) in [
            (Modifiers::default(), 0),
            (
                Modifiers {
                    shift: true,
                    ..Modifiers::default()
                },
                4,
            ),
            (
                Modifiers {
                    alt: true,
                    ..Modifiers::default()
                },
                8,
            ),
            (
                Modifiers {
                    control: true,
                    ..Modifiers::default()
                },
                16,
            ),
            (
                Modifiers {
                    shift: true,
                    alt: true,
                    control: true,
                    ..Modifiers::default()
                },
                28,
            ),
        ] {
            let mut vt = Vt::new(80, 24);
            vt.write(b"\x1b[?1002h");
            if mode != 0 {
                vt.write(format!("\x1b[?{mode}h").as_bytes());
            }
            let expected = |button: u8, release, x: u8| match mode {
                1006 => format!(
                    "\x1b[<{};{};2{}",
                    button + bits,
                    x / 10 + 1,
                    if release { 'm' } else { 'M' }
                )
                .into_bytes(),
                1016 => format!(
                    "\x1b[<{};{x};25{}",
                    button + bits,
                    if release { 'm' } else { 'M' }
                )
                .into_bytes(),
                1015 => format!(
                    "\x1b[{};{};2M",
                    if release { 3 } else { button } + bits + 32,
                    x / 10 + 1
                )
                .into_bytes(),
                _ => vec![
                    0x1b,
                    b'[',
                    b'M',
                    if release { 3 } else { button } + bits + 32,
                    x / 10 + 33,
                    34,
                ],
            };
            for (action, button, release, x) in [
                (GHOSTTY_MOUSE_ACTION_PRESS, 0, false, 15),
                (GHOSTTY_MOUSE_ACTION_MOTION, 32, false, 25),
                (GHOSTTY_MOUSE_ACTION_RELEASE, 0, true, 25),
            ] {
                assert_eq!(
                    vt.encode_mouse(
                        action,
                        Some(GHOSTTY_MOUSE_BUTTON_LEFT),
                        crate::terminal::input::pointer::mouse_mods(mods),
                        crate::terminal::vt::MousePoint::new(x as f32, 25.0, cell),
                        true
                    ),
                    expected(button, release, x),
                    "mode {mode}, modifiers {bits}, action {action}",
                );
            }
            let wheels = crate::terminal::input::pointer::scroll_mouse_bytes(
                &mut vt,
                gpui::point(1, 1),
                mods,
                crate::terminal::vt::MousePoint::new(15.0, 25.0, cell),
            );
            assert_eq!(
                wheels,
                [expected(64, false, 15), expected(66, false, 15)].concat(),
                "mode {mode}, modifiers {bits}"
            );
        }
    }
}

#[test]
fn scroll_speed_accumulates_wheel_and_trackpad_remainders_in_mouse_reports() {
    use gpui::{ScrollDelta, TouchPhase, point, px, size};
    let cell = size(px(10.0), px(20.0));
    for (delta, expected) in [
        (
            ScrollDelta::Lines(point(0.0, 1.0)),
            if cfg!(target_os = "macos") {
                vec![1, 2, 1, 2]
            } else {
                vec![0, 1, 0, 1]
            },
        ),
        (
            ScrollDelta::Pixels(point(px(0.0), px(10.0))),
            vec![0, 0, 0, 1],
        ),
    ] {
        let mut scrolled = point(0.0, 0.0);
        let mut vt = Vt::new(80, 24);
        vt.write(b"\x1b[?1000h\x1b[?1006h");
        for count in expected {
            let steps = crate::terminal::input::pointer::scroll_delta_steps(
                &mut scrolled,
                delta,
                TouchPhase::Moved,
                cell,
                80,
                24,
                0.5,
            );
            assert_eq!(steps, point(0, count));
            assert_eq!(
                crate::terminal::input::pointer::scroll_mouse_bytes(
                    &mut vt,
                    steps,
                    Modifiers::default(),
                    crate::terminal::vt::MousePoint::new(15.0, 25.0, (10.0, 20.0))
                ),
                b"\x1b[<64;2;2M".repeat(count as usize)
            );
        }
    }
    // Ghostty's multiplier affects the vertical axis only.
    let mut scrolled = point(0.0, 0.0);
    assert_eq!(
        crate::terminal::input::pointer::scroll_delta_steps(
            &mut scrolled,
            ScrollDelta::Lines(point(1.0, 0.0)),
            TouchPhase::Moved,
            cell,
            80,
            24,
            0.5
        ),
        point(1, 0)
    );
    assert_eq!(
        crate::terminal::input::pointer::scroll_delta_steps(
            &mut scrolled,
            ScrollDelta::Pixels(point(px(10.0), px(-40.0))),
            TouchPhase::Moved,
            cell,
            80,
            24,
            0.5
        ),
        point(1, -1)
    );
}

#[test]
fn touchpad_moves_add_up_to_whole_lines() {
    use gpui::TouchPhase::*;
    let mut s = 0.0;
    assert_eq!(
        crate::terminal::input::pointer::scroll_steps(&mut s, Started, 0.0, 40.0),
        0
    );
    let total: i32 = (0..12)
        .map(|_| crate::terminal::input::pointer::scroll_steps(&mut s, Moved, 0.25, 40.0))
        .sum();
    assert_eq!(total, 3, "twelve quarter lines: not twelve lines");
    assert_eq!(
        crate::terminal::input::pointer::scroll_steps(&mut s, Started, 0.0, 40.0),
        0
    );
    assert_eq!(
        crate::terminal::input::pointer::scroll_steps(&mut s, Moved, -0.5, 40.0),
        0,
        "a new gesture forgets the last one's leftover"
    );
    assert_eq!(
        crate::terminal::input::pointer::scroll_steps(&mut s, Moved, -0.6, 40.0),
        -1
    );
}

#[test]
fn horizontal_and_vertical_scroll_report_sgr_wheel_buttons() {
    use gpui::{ScrollDelta, TouchPhase, point, px, size};
    let mut vt = Vt::new(80, 24);
    vt.write(b"\x1b[?1000h\x1b[?1006h");
    let cell = size(px(10.0), px(20.0));
    let mut scrolled = point(0.0, 0.0);
    for (delta, expected) in [
        (point(10.0, 0.0), b"\x1b[<66;2;2M".as_slice()),
        (point(-10.0, 0.0), b"\x1b[<67;2;2M".as_slice()),
        (point(0.0, 20.0), b"\x1b[<64;2;2M".as_slice()),
        (point(0.0, -20.0), b"\x1b[<65;2;2M".as_slice()),
        (point(-10.0, 20.0), b"\x1b[<64;2;2M\x1b[<67;2;2M".as_slice()),
    ] {
        let steps = crate::terminal::input::pointer::scroll_delta_steps(
            &mut scrolled,
            ScrollDelta::Pixels(point(px(delta.x), px(delta.y))),
            TouchPhase::Moved,
            cell,
            80,
            24,
            1.0,
        );
        assert_eq!(
            crate::terminal::input::pointer::scroll_mouse_bytes(
                &mut vt,
                steps,
                Modifiers::default(),
                crate::terminal::vt::MousePoint::new(15.0, 25.0, (10.0, 20.0))
            ),
            expected
        );
    }
    let steps = crate::terminal::input::pointer::scroll_delta_steps(
        &mut scrolled,
        ScrollDelta::Lines(point(1.0, -1.0)),
        TouchPhase::Moved,
        cell,
        80,
        24,
        1.0,
    );
    let count = if cfg!(target_os = "macos") { 3 } else { 1 };
    assert_eq!(steps, point(1, -count));
    assert_eq!(
        crate::terminal::input::pointer::scroll_mouse_bytes(
            &mut vt,
            steps,
            Modifiers::default(),
            crate::terminal::vt::MousePoint::new(15.0, 25.0, (10.0, 20.0))
        ),
        [
            b"\x1b[<65;2;2M".repeat(count as usize),
            b"\x1b[<66;2;2M".to_vec()
        ]
        .concat()
    );
}

#[test]
fn scroll_axes_accumulate_independently_and_reset_together() {
    use gpui::{ScrollDelta, TouchPhase::*, point, px, size};
    let mut scrolled = point(0.0, 0.0);
    let mut steps = |phase, x, y| {
        crate::terminal::input::pointer::scroll_delta_steps(
            &mut scrolled,
            ScrollDelta::Pixels(point(px(x), px(y))),
            phase,
            size(px(10.0), px(20.0)),
            80,
            24,
            1.0,
        )
    };
    assert_eq!(steps(Moved, 6.0, 8.0), point(0, 0));
    assert_eq!(steps(Moved, 5.0, 8.0), point(1, 0));
    assert_eq!(steps(Moved, 0.0, 8.0), point(0, 1));
    assert_eq!(steps(Started, 0.0, 0.0), point(0, 0));
    assert_eq!(steps(Moved, -9.0, -19.0), point(0, 0));
    assert_eq!(steps(Moved, -2.0, -2.0), point(-1, -1));
    assert_eq!(steps(Ended, 100.0, 100.0), point(0, 0));
}

#[test]
fn macos_wheel_events_scroll_as_in_ghostty() {
    use crate::terminal::input::pointer::macos_wheel_steps as steps;
    assert_eq!(steps(0.1), 3, "a slow notch");
    assert_eq!(steps(-0.1), -3);
    assert_eq!(steps(1.5), 4, "a fast spin's tick, its half line dropped");
    assert_eq!(steps(0.0), 0);
}
