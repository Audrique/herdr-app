/// Display a binding using the native platform's modifier labels.
pub fn shortcut_label(binding: &str) -> String {
    let mac = cfg!(target_os = "macos");
    let os = if mac {
        gpui::OperatingSystem::Mac
    } else if cfg!(target_os = "windows") {
        gpui::OperatingSystem::Windows
    } else {
        gpui::OperatingSystem::Linux
    };
    let separator = if mac { "" } else { " " };
    let [ctrl, alt, shift, platform, function] = if mac {
        ["⌃", "⌥", "⇧", "⌘", "Fn"]
    } else {
        ["Ctrl", "Alt", "⇧", "Super", "Fn"]
    };
    binding
        .split_whitespace()
        .map(|stroke| {
            let Ok(gpui::Keystroke { modifiers, key, .. }) =
                gpui::Keystroke::parse_with_os(stroke, os)
            else {
                return stroke.to_owned();
            };
            let label: String = match key.as_str() {
                "control" => ctrl.into(),
                "alt" => alt.into(),
                "shift" => shift.into(),
                "platform" => platform.into(),
                "function" => function.into(),
                "escape" => "Esc".into(),
                "pageup" => "Page Up".into(),
                "pagedown" => "Page Down".into(),
                _ => {
                    let mut chars = key.chars();
                    chars
                        .next()
                        .into_iter()
                        .flat_map(char::to_uppercase)
                        .chain(chars)
                        .collect()
                }
            };
            [
                modifiers.control.then_some(ctrl),
                modifiers.alt.then_some(alt),
                modifiers.shift.then_some(shift),
                modifiers.platform.then_some(platform),
                modifiers.function.then_some(function),
                Some(label.as_str()),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(separator)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn shortcut_labels_follow_the_key_grammar() {
        use super::shortcut_label;
        for (keys, linux, mac) in [
            ("ctrl-shift-t", "Ctrl ⇧ T", "⌃⇧T"),
            ("sHiFt-cTrL->", "Ctrl ⇧ >", "⌃⇧>"),
            ("ctrl->", "Ctrl >", "⌃>"),
            ("ctrl-a->ä", "Ctrl A", "⌃A"),
            ("ctrl--", "Ctrl -", "⌃-"),
            ("-", "-", "-"),
            ("f2", "F2", "F2"),
            ("ctrl-shift", "Ctrl ⇧", "⌃⇧"),
            ("shift-ctrl", "Ctrl ⇧", "⌃⇧"),
            ("cmd-alt-shift-ctrl-fn", "Ctrl Alt Super Fn ⇧", "⌃⌥⌘Fn⇧"),
            (
                "secondary-T f2 ctrl--",
                "Ctrl ⇧ T, F2, Ctrl -",
                "⇧⌘T, F2, ⌃-",
            ),
            ("ctrl-a", "Ctrl A", "⌃A"),
            ("ctrl a", "Ctrl, A", "⌃, A"),
            ("shift-a", "⇧ A", "⇧A"),
            ("shift a", "⇧, A", "⇧, A"),
            ("shift-pageup win-]", "⇧ Page Up, Super ]", "⇧Page Up, ⌘]"),
            ("   ", "", ""),
        ] {
            assert_eq!(
                shortcut_label(keys),
                if cfg!(target_os = "macos") {
                    mac
                } else {
                    linux
                },
                "{keys}"
            );
        }
    }
}
