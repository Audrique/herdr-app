pub(in crate::terminal) mod win32;

use crate::terminal::{TerminalView, vt};
use ghostty_sys::*;
use gpui::*;

pub(in crate::terminal) fn synthetic_key(keys: &str) -> Result<KeyDownEvent, String> {
    let invalid = || format!("unknown terminal key {keys:?}; use one key in keys.json syntax");
    let os = if cfg!(target_os = "macos") {
        gpui::OperatingSystem::Mac
    } else if cfg!(target_os = "windows") {
        gpui::OperatingSystem::Windows
    } else {
        gpui::OperatingSystem::Linux
    };
    let mut keystroke = Keystroke::parse_with_os(keys, os).map_err(|_| invalid())?;
    let (key, shifted, base) = map_key(&keystroke.key).ok_or_else(invalid)?;
    if key == GHOSTTY_KEY_UNIDENTIFIED || keystroke.key_char.is_some() {
        return Err(invalid());
    }
    let modifiers = keystroke.modifiers;
    if !(modifiers.control || cfg!(target_os = "macos") && modifiers.platform) {
        keystroke.key_char = base.map(|base| {
            let text = if shifted || modifiers.shift {
                SHIFTED_KEYS
                    .iter()
                    .find(|(_, unshifted)| *unshifted == base)
                    .map_or_else(|| base.to_ascii_uppercase(), |(shifted, _)| *shifted)
            } else {
                base
            };
            text.to_string()
        });
    }
    Ok(KeyDownEvent {
        keystroke,
        is_held: false,
        prefer_character_input: false,
    })
}

/// What a key press sends to the program: the key described to libghostty,
/// which encodes it once, in the mode the program asked for (as Ghostty does).
pub(in crate::terminal) fn key_bytes(vt: &mut vt::Vt, ev: &KeyDownEvent) -> Option<Vec<u8>> {
    key_bytes_with_alt_override(vt, ev, false)
}

pub(in crate::terminal) fn key_bytes_with_alt_override(
    vt: &mut vt::Vt,
    ev: &KeyDownEvent,
    force_alt: bool,
) -> Option<Vec<u8>> {
    // GPUI sets this preference on replayed shortcut prefixes too; only
    // Windows' native composition previews defer to the text input handler.
    #[cfg(windows)]
    if ev.prefer_character_input && gpui_windows::is_native_character_input(ev) {
        return None;
    }
    let k = &ev.keystroke;
    let m = k.modifiers;
    // libghostty leaves these aliases to fixterms, but GPUI drops their
    // control text. Legacy needs explicit aliases; negotiated modes keep the chord.
    if !vt.win32.on
        && vt.kitty_keyboard_flags() == 0
        && m.control
        && !m.alt
        && !m.platform
        && !m.function
    {
        let alias = match k.key.as_str() {
            "[" if !m.shift => Some((GHOSTTY_KEY_BRACKET_LEFT, GHOSTTY_KEY_ESCAPE)),
            "i" if !m.shift => Some((GHOSTTY_KEY_I, GHOSTTY_KEY_TAB)),
            "m" if !m.shift => Some((GHOSTTY_KEY_M, GHOSTTY_KEY_ENTER)),
            _ => None,
        };
        if let Some((key, alias)) = alias {
            let legacy = vt.encode_key(alias, 0, 0, None, None);
            return Some(control_alias_bytes(vt, key, &k.key, false, legacy));
        }
        if matches!(k.key.as_str(), "-" | "_") {
            let shifted = m.shift || k.key == "_";
            let text = if shifted { "_" } else { "-" };
            return Some(control_alias_bytes(
                vt,
                GHOSTTY_KEY_MINUS,
                text,
                shifted,
                vec![0x1f],
            ));
        }
    }
    if vt.win32.on && vt.kitty_keyboard_flags() == 0 {
        if k.key == "enter" && (m.shift || m.control || m.alt) {
            return Some(crate::terminal::input::keyboard::win32::enter(
                m.shift, m.control, m.alt,
            ));
        }
        // ConPTY combines a bare Escape with the next key as an Alt chord.
        if k.key == "escape" {
            return Some(crate::terminal::input::keyboard::win32::escape(
                m.shift, m.control, m.alt,
            ));
        }
    }
    let Some((key, shifted, unshifted)) = map_key(&k.key) else {
        return k.key_char.as_ref().map(|text| text.as_bytes().to_vec());
    };
    let mut mods: GhosttyMods = 0;
    if m.shift || shifted {
        mods |= GHOSTTY_MODS_SHIFT as GhosttyMods;
    }
    if m.control {
        mods |= GHOSTTY_MODS_CTRL as GhosttyMods;
    }
    if m.alt {
        mods |= GHOSTTY_MODS_ALT as GhosttyMods;
        #[cfg(target_os = "macos")]
        if k.option_side == Some(gpui::OptionSide::Right)
            || (k.option_side == Some(gpui::OptionSide::Both)
                && gpui_macos::option_as_alt() == gpui_macos::OptionAsAlt::Right)
        {
            mods |= GHOSTTY_MODS_ALT_SIDE as GhosttyMods;
        }
    }
    if m.platform {
        mods |= GHOSTTY_MODS_SUPER as GhosttyMods;
    }
    let text = match k.key.as_str() {
        "space" => Some(" ".to_owned()),
        _ => k.key_char.clone(),
    };
    // macOS translates Option into text unless it is configured as Alt.
    // That text can be ASCII too (Slovenian Shift-Option-2 -> "@").
    // Other platforms keep Alt shortcuts unless they produced non-ASCII text.
    let mut consumed = mods & GHOSTTY_MODS_SHIFT as GhosttyMods;
    // A named Alt stroke carries a modifier without native Option text.
    let force_alt = force_alt && m.alt;
    let option_as_alt = force_alt || {
        #[cfg(target_os = "macos")]
        {
            gpui_macos::option_as_alt().uses_alt(k.option_side)
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    };
    if m.alt
        && !option_as_alt
        && text
            .as_deref()
            .is_some_and(|t| !t.is_empty() && (cfg!(target_os = "macos") || !t.is_ascii()))
    {
        consumed |= GHOSTTY_MODS_ALT as GhosttyMods;
    }
    Some(vt.encode_key_with_alt_override(
        key,
        mods,
        consumed,
        text.as_deref(),
        unshifted,
        force_alt,
    ))
}

fn control_alias_bytes(
    vt: &mut vt::Vt,
    key: GhosttyKey,
    text: &str,
    shifted: bool,
    legacy: Vec<u8>,
) -> Vec<u8> {
    // libghostty has no mode-2 getter. Probe with printable base text so its
    // encoder can preserve the chord when modifyOtherKeys requests CSI 27.
    let mods = GHOSTTY_MODS_CTRL as GhosttyMods
        | if shifted {
            GHOSTTY_MODS_SHIFT as GhosttyMods
        } else {
            0
        };
    let encoded = vt.encode_key(key, mods, 0, Some(text), text.chars().next());
    if encoded.starts_with(b"\x1b[27;") {
        encoded
    } else {
        legacy
    }
}

const SHIFTED_KEYS: &[(char, char)] = &[
    ('~', '`'),
    ('!', '1'),
    ('@', '2'),
    ('#', '3'),
    ('$', '4'),
    ('%', '5'),
    ('^', '6'),
    ('&', '7'),
    ('*', '8'),
    ('(', '9'),
    (')', '0'),
    ('_', '-'),
    ('+', '='),
    ('{', '['),
    ('}', ']'),
    ('|', '\\'),
    (':', ';'),
    ('"', '\''),
    ('<', ','),
    ('>', '.'),
    ('?', '/'),
];

fn map_key(key: &str) -> Option<(GhosttyKey, bool, Option<char>)> {
    let named = match key {
        "enter" => GHOSTTY_KEY_ENTER,
        "tab" => GHOSTTY_KEY_TAB,
        "escape" => GHOSTTY_KEY_ESCAPE,
        "backspace" => GHOSTTY_KEY_BACKSPACE,
        "space" => return Some((GHOSTTY_KEY_SPACE, false, Some(' '))),
        "delete" => GHOSTTY_KEY_DELETE,
        "insert" => GHOSTTY_KEY_INSERT,
        "home" => GHOSTTY_KEY_HOME,
        "end" => GHOSTTY_KEY_END,
        "pageup" => GHOSTTY_KEY_PAGE_UP,
        "pagedown" => GHOSTTY_KEY_PAGE_DOWN,
        "up" => GHOSTTY_KEY_ARROW_UP,
        "down" => GHOSTTY_KEY_ARROW_DOWN,
        "left" => GHOSTTY_KEY_ARROW_LEFT,
        "right" => GHOSTTY_KEY_ARROW_RIGHT,
        _ => GHOSTTY_KEY_UNIDENTIFIED,
    };
    if named != GHOSTTY_KEY_UNIDENTIFIED {
        return Some((named, false, None));
    }
    // C enums are int on Linux and unsigned on macOS, so offsets take the constants' own type.
    if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<u8>().ok())
        && (1..=12).contains(&n)
    {
        return Some((GHOSTTY_KEY_F1 + (n - 1) as GhosttyKey, false, None));
    }
    let mut chars = key.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    let (base, shifted) = match SHIFTED_KEYS.iter().find(|(s, _)| *s == c) {
        Some((_, b)) => (*b, true),
        None => (c, false),
    };
    let code = match base {
        'a'..='z' => GHOSTTY_KEY_A + (base as u8 - b'a') as GhosttyKey,
        '0'..='9' => GHOSTTY_KEY_DIGIT_0 + (base as u8 - b'0') as GhosttyKey,
        '`' => GHOSTTY_KEY_BACKQUOTE,
        '\\' => GHOSTTY_KEY_BACKSLASH,
        '[' => GHOSTTY_KEY_BRACKET_LEFT,
        ']' => GHOSTTY_KEY_BRACKET_RIGHT,
        ',' => GHOSTTY_KEY_COMMA,
        '=' => GHOSTTY_KEY_EQUAL,
        '-' => GHOSTTY_KEY_MINUS,
        '.' => GHOSTTY_KEY_PERIOD,
        '\'' => GHOSTTY_KEY_QUOTE,
        ';' => GHOSTTY_KEY_SEMICOLON,
        '/' => GHOSTTY_KEY_SLASH,
        _ => GHOSTTY_KEY_UNIDENTIFIED,
    };
    Some((code, shifted, Some(base)))
}

impl TerminalView {
    pub fn send_key(&mut self, keys: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let event = synthetic_key(keys)?;
        if self.grid.borrow().channel.is_none() {
            return Err(format!(
                "terminal {:?} has no attached input channel",
                self.address
            ));
        }
        self.send_key_event(&event, true, cx);
        Ok(())
    }

    pub(in crate::terminal) fn key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.find_field_focused(window, cx) {
            self.find_key_down(ev, window, cx);
            return;
        }
        if crate::mods::whistle_normal() || self.send_key_event(ev, false, cx) {
            cx.stop_propagation();
        }
    }

    fn send_key_event(
        &mut self,
        ev: &KeyDownEvent,
        force_alt: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &ev.keystroke;
        // Typing clears a selection, as in Herdr.
        if !k.key.starts_with("shift") && !k.key.starts_with("control") && !k.key.starts_with("alt")
        {
            self.clear_selection(cx);
        }
        let bytes = key_bytes_with_alt_override(&mut self.grid.borrow_mut().vt, ev, force_alt);
        if let Some(bytes) = bytes {
            self.send(&bytes);
            return true;
        }
        false
    }
}
