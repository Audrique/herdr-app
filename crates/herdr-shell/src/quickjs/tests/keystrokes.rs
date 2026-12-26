use gpui::{Keystroke, Modifiers};

/// The chord a script compares against is the same on every platform.
///
/// Built from `Modifiers` directly rather than from a simulated key press,
/// so the assertion is about the spelling and not about whichever platform
/// this suite happens to run on — which is the exact hole that let
/// `Keystroke::unparse` ship here in the first place. On macOS it is right
/// and on Linux it answered `super-s`, so a test that ran only on macOS
/// agreed with it.
#[test]
fn the_platform_modifier_is_spelled_cmd_everywhere() {
    let chord = |modifiers: Modifiers, key: &str| {
        crate::quickjs::execution::context::script_keystroke(&Keystroke {
            modifiers,
            key: key.to_owned(),
            key_char: None,
        })
    };

    assert_eq!(chord(Modifiers::command(), "s"), "cmd-s");
    assert_eq!(
        chord(Modifiers::command_shift(), "p"),
        "cmd-shift-p",
        "the modifier order is GPUI's own, so a chord round-trips through parse"
    );
    assert_eq!(chord(Modifiers::control(), "c"), "ctrl-c");
    assert_eq!(chord(Modifiers::alt(), "f"), "alt-f");
    assert_eq!(chord(Modifiers::none(), "escape"), "escape");
}

/// And it is a spelling `Keystroke::parse` accepts, on every platform.
///
/// This is what makes a binding and the event it produces agree: the same
/// text a script passes to `cx.bind_keys` is the text it will be handed
/// back. Asserted rather than assumed, because `parse` accepting `cmd`
/// away from macOS is the property the choice rests on.
#[test]
fn the_spelling_round_trips_through_gpui_parse() {
    for chord in ["cmd-s", "cmd-shift-p", "ctrl-alt-delete", "escape"] {
        let parsed = Keystroke::parse(chord).expect("every spelling here must parse");
        assert_eq!(
            crate::quickjs::execution::context::script_keystroke(&parsed),
            chord,
            "`{chord}` must come back as it went in"
        );
    }
}
