use gpui::{MouseButton, NavigationDirection};

const BUTTONS: &[(&str, MouseButton)] = &[
    ("left", MouseButton::Left),
    ("right", MouseButton::Right),
    ("middle", MouseButton::Middle),
    ("back", MouseButton::Navigate(NavigationDirection::Back)),
    (
        "forward",
        MouseButton::Navigate(NavigationDirection::Forward),
    ),
];

pub(crate) fn names() -> Vec<&'static str> {
    BUTTONS.iter().map(|(name, _)| *name).collect()
}

pub(crate) fn parse(name: &str) -> Option<MouseButton> {
    BUTTONS
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, button)| *button)
}

pub(crate) fn name(button: MouseButton) -> &'static str {
    BUTTONS
        .iter()
        .find(|(_, value)| *value == button)
        .map_or("left", |(key, _)| *key)
}
