#[cfg(target_os = "macos")]
pub(crate) mod check;

use gpui::*;
use herdr_shell::action::ShellAction;

actions!(herdr, [Quit, Hide, HideOthers, ShowAll, Settings]);

pub fn init(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Settings, _| {
        crate::mods::request(crate::mods::Request::Run {
            name: "app.settings".into(),
            args: serde_json::Value::Null,
        })
    });
    refresh_menus(cx);
}

pub fn action(name: &str) -> Option<Box<dyn Action>> {
    match name {
        "app.quit" => Some(Box::new(Quit)),
        "app.hide" => Some(Box::new(Hide)),
        "app.hide_others" => Some(Box::new(HideOthers)),
        "app.show_all" => Some(Box::new(ShowAll)),
        "app.settings" => Some(Box::new(Settings)),
        _ => None,
    }
}

/// Builds the menu bar again. macOS takes each item's key from the keymap
/// when the bar is built, so rebuild it after keys.json loads.
pub fn refresh_menus(cx: &mut App) {
    cx.set_menus(menus());
}

/// An item that runs a command as keys.json names it (`pane.split:right`).
/// It is the same action as the key's, so the item shows the person's key.
fn command(title: &str, command: &str) -> MenuItem {
    MenuItem::Action {
        name: title.to_owned().into(),
        action: action(command).unwrap_or_else(|| Box::new(ShellAction::new(command.to_owned()))),
        os_action: None,
        checked: false,
        disabled: false,
    }
}

/// Menu items keep the terminal command's shortcut, but editing belongs to
/// a focused control that handles editing. Other focus keeps the terminal fallback.
pub fn dispatch_edit(
    action: &ShellAction,
    terminal_focused: bool,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if terminal_focused {
        return false;
    }
    let action: Box<dyn Action> = match action.id() {
        "terminal.copy" => Box::new(gpui_base::input::Copy),
        "terminal.paste" => Box::new(gpui_base::input::Paste),
        _ => return false,
    };
    if !window.is_action_available(action.as_ref(), cx) {
        return false;
    }
    window.dispatch_action(action, cx);
    true
}

/// GPUI registers the menu named "Window" as the app's windows menu, so
/// macOS adds its own window items there (tiling, the window list).
pub(crate) fn menus() -> Vec<Menu> {
    vec![
        Menu::new("Herdr").items([
            command("Settings…", "app.settings"),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            command("Hide Herdr", "app.hide"),
            command("Hide Others", "app.hide_others"),
            command("Show All", "app.show_all"),
            MenuItem::separator(),
            command("Quit Herdr", "app.quit"),
        ]),
        Menu::new("File").items([
            command("New Tab", "tab.new"),
            command("New Space", "space.new"),
            MenuItem::separator(),
            command("Split Right", "pane.split:right"),
            command("Split Down", "pane.split:down"),
            MenuItem::separator(),
            command("Rename Tab…", "tab.rename"),
            command("Rename Space…", "space.rename"),
            MenuItem::separator(),
            command("Close Pane", "pane.close"),
            command("Close Tab", "tab.close"),
            command("Close Space", "space.close"),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Copy", ShellAction::new("terminal.copy"), OsAction::Copy),
            MenuItem::os_action("Paste", ShellAction::new("terminal.paste"), OsAction::Paste),
            MenuItem::separator(),
            command("Find…", "terminal.search"),
        ]),
        Menu::new("View").items([
            command("Toggle Sidebar", "layout.toggle:sidebar"),
            command("Zoom Pane", "pane.zoom"),
        ]),
        Menu::new("Window").items([
            command("Minimize", "window.minimize"),
            command("Zoom", "window.maximize"),
            MenuItem::separator(),
            command("Go to Tab…", "mod.open:picker"),
            command("Next Tab", "tab.next"),
            command("Previous Tab", "tab.prev"),
            command("Next Space", "space.next"),
            command("Previous Space", "space.prev"),
            command("Next Agent", "agent.next"),
            command("Previous Agent", "agent.prev"),
        ]),
        Menu::new("Help").items([
            command("Keyboard Shortcuts", "app.help"),
            command("Welcome to Herdr", "app.welcome"),
        ]),
    ]
}

#[cfg(test)]
mod tests {
    // Not `super::*`: gpui's `test` attribute would replace the standard one.
    use super::{ShellAction, menus};
    use gpui::{Action, Keymap, Menu, MenuItem};

    fn actions(items: &[MenuItem], out: &mut Vec<(String, Box<dyn Action>)>) {
        for item in items {
            match item {
                MenuItem::Action { name, action, .. } => {
                    out.push((name.to_string(), action.boxed_clone()))
                }
                MenuItem::Submenu(menu) => actions(&menu.items, out),
                _ => {}
            }
        }
    }

    fn all(menus: &[Menu]) -> Vec<(String, Box<dyn Action>)> {
        let mut out = Vec::new();
        for menu in menus {
            actions(&menu.items, &mut out);
        }
        out
    }

    /// A renamed command would leave an item that does nothing.
    #[test]
    fn every_menu_item_runs_a_command() {
        let menus = menus();
        for (title, action) in all(&menus) {
            let Some(shell) = action.as_any().downcast_ref::<ShellAction>() else {
                continue;
            };
            let (name, value) = shell
                .id()
                .split_once(':')
                .map_or((shell.id(), None), |(n, v)| (n, Some(v)));
            let c = crate::commands::find(name)
                .unwrap_or_else(|| panic!("{title}: no command {name:?}"));
            if let Some(v) = value {
                assert!(
                    !crate::commands::shorthand(c, v).is_null(),
                    "{title}: {name} takes no {v:?}"
                );
            }
        }
        assert!(menus.iter().any(|m| m.name == "Window"));
    }

    /// Items show the key the keymap binds to the same command.
    #[cfg(target_os = "macos")]
    #[gpui::test]
    fn menu_items_show_the_shipped_keys(cx: &mut gpui::TestAppContext) {
        let keymap = Keymap::new(
            cx.read(|cx| crate::keys::parse(crate::keys::DEFAULTS, cx))
                .unwrap(),
        );
        let menus = menus();
        let items = all(&menus);
        let key = |title: &str| {
            let (_, action) = items.iter().find(|(t, _)| t == title).unwrap();
            keymap
                .bindings_for_action(action.as_ref())
                .next()
                .map(|b| b.keystrokes()[0].unparse(gpui::OperatingSystem::Mac))
        };
        for label in [
            "New Tab",
            "Split Right",
            "Settings…",
            "Quit Herdr",
            "Toggle Sidebar",
        ] {
            assert_eq!(key(label), None);
        }
        assert_eq!(key("Copy").as_deref(), Some("cmd-c"));
        assert_eq!(key("Paste").as_deref(), Some("cmd-v"));
    }

    #[gpui::test]
    fn clipboard_items_show_personal_keys(cx: &mut gpui::TestAppContext) {
        let keymap = Keymap::new(
            cx.read(|cx| {
                crate::keys::parse(
                    r#"{"global":{"cmd-alt-c":"terminal.copy","cmd-alt-v":"terminal.paste"}}"#,
                    cx,
                )
            })
            .unwrap(),
        );
        let items = all(&menus());
        for (title, shortcut) in [("Copy", "cmd-alt-c"), ("Paste", "cmd-alt-v")] {
            let (_, action) = items.iter().find(|(name, _)| name == title).unwrap();
            assert_eq!(
                keymap
                    .bindings_for_action(action.as_ref())
                    .next()
                    .unwrap()
                    .keystrokes()[0],
                gpui::KeyBinding::new(shortcut, gpui::NoAction, None).keystrokes()[0]
            );
        }
    }
}
