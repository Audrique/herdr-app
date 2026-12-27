use super::file::parse_person;
use super::*;
use crate::layout::Look;
use serde_json::json;

#[test]
fn terminal_switches_round_trip_independently() {
    let defaults = serde_json::to_value(Settings::default()).unwrap();
    for (key, enabled) in [
        ("font_ligatures", false),
        ("terminal_rtl", false),
        ("clipboard_write", true),
        ("copy_on_select", true),
        ("pane_scrollbars", true),
    ] {
        assert_eq!(defaults[key], enabled, "{key}");
        let updated: Person = serde_json::from_value(json!({(key):!enabled})).unwrap();
        let saved = serde_json::to_value(updated).unwrap();
        assert_eq!(saved[key], !enabled, "{key}");
        let restored: Person = serde_json::from_value(saved).unwrap();
        let settings = Settings::compose(&restored, &Look::default());
        assert_eq!(
            serde_json::to_value(settings).unwrap()[key],
            !enabled,
            "{key}"
        );
        assert!(serde_json::from_value::<Person>(json!({(key): "yes"})).is_err());
    }
}

#[test]
fn retired_preferences_cannot_reenable_reporting_or_change_graphite() {
    let raw = r##"{"telemetry":true,"updates":"auto","appearance":"light","theme":"paper","colors":{"background":"#ffffff"},"font":"Local Mono","font_size":18}"##;
    let person = parse_person(raw).unwrap();
    let serialized = serde_json::to_value(&person).unwrap();
    for field in ["telemetry", "updates", "appearance", "theme", "colors"] {
        assert!(serialized.get(field).is_none());
    }
    let prefs = Settings::compose(&person, &crate::layout::Look::default());
    assert_eq!(
        (prefs.font_family.as_str(), prefs.font_size),
        ("Local Mono", 18.0)
    );
    assert!(prefs.dark);
    assert_eq!(prefs.theme, THEME);
    assert_eq!(theme()["background"], "#17191d");
}

#[test]
fn terminal_multipliers_inherit_round_trip_and_clamp() {
    let compose = |person: &Person, look: &Look| {
        let s = Settings::compose(person, look);
        (
            s.terminal_line_height,
            s.terminal_cell_width,
            s.terminal_scroll_speed,
        )
    };
    let none = Look::default();
    assert_eq!(compose(&Person::default(), &none), (1.0, 1.0, 1.0));
    let person = parse_person(
        r#"{"terminal_line_height":1.3,"terminal_cell_width":0.95,"terminal_scroll_speed":0.5}"#,
    )
    .unwrap();
    let restored = serde_json::from_value(serde_json::to_value(&person).unwrap()).unwrap();
    assert_eq!(compose(&restored, &none), (1.3, 0.95, 0.5));
    let look: Look = serde_json::from_value(
        json!({"terminal_line_height":0.1,"terminal_cell_width":1.1,"terminal_scroll_speed":10}),
    )
    .unwrap();
    assert_eq!(compose(&person, &look), (0.8, 1.1, 5.0));
    let small = Look {
        terminal_cell_width: Some(0.1),
        ..Default::default()
    };
    assert_eq!(compose(&person, &small), (1.3, 0.8, 0.5));
    let large = Person {
        terminal_line_height: 5.0,
        terminal_cell_width: 5.0,
        terminal_scroll_speed: 0.0,
        ..person
    };
    assert_eq!(compose(&large, &none), (2.0, 2.0, 0.1));
}

#[test]
fn declarative_terminal_settings_apply_to_the_main_layout() {
    let main: crate::layout::Node =
        serde_json::from_str(include_str!("../../../defaults/layouts/main.json")).unwrap();
    let person =
        parse_person(r#"{"font":"Terminal","font_size":19,"ui_font":"Interface"}"#).unwrap();
    let settings = Settings::compose(&person, &main.look);
    assert_eq!(
        (
            settings.font_family.as_str(),
            settings.font_size,
            settings.ui_font_family.as_str()
        ),
        ("Terminal", 19.0, "Interface")
    );
    assert_eq!(settings.terminal_padding, [6.0, 18.0]);
    assert_eq!(
        Settings::compose(&Person::default(), &main.look).font_size,
        14.0
    );
}

#[test]
fn option_as_alt_defaults_to_auto_and_round_trips() {
    let default: Person = serde_json::from_str("{}").unwrap();
    assert_eq!(default.option_as_alt, OptionAsAlt::Auto);
    for (value, expected) in [
        ("auto", OptionAsAlt::Auto),
        ("off", OptionAsAlt::Off),
        ("on", OptionAsAlt::On),
        ("left", OptionAsAlt::Left),
        ("right", OptionAsAlt::Right),
    ] {
        let person: Person =
            serde_json::from_value(serde_json::json!({"option_as_alt": value})).unwrap();
        let settings = Settings::compose(&person, &crate::layout::Look::default());
        assert_eq!(settings.option_as_alt, expected);
        assert_eq!(
            serde_json::to_value(settings).unwrap()["option_as_alt"],
            value
        );
    }
    assert!(
        serde_json::from_value::<Person>(serde_json::json!({"option_as_alt": "invalid"})).is_err()
    );
}

#[test]
fn normal_and_bold_weights_have_separate_defaults_and_overrides() {
    let default = Person::default();
    let saved = serde_json::to_value(&default).unwrap();
    let defaults = serde_json::to_value(Settings::default()).unwrap();
    for (key, weight) in [("font_weight", 500), ("font_weight_bold", 700)] {
        assert!(saved.get(key).is_none());
        assert_eq!(defaults[key], weight);
        for weight in [50, 100, 300, 400, 600, 900, 950] {
            let person = serde_json::from_value(json!({(key):weight})).unwrap();
            let settings = Settings::compose(&person, &Look::default());
            assert_eq!(serde_json::to_value(&settings).unwrap()[key], weight);
            assert_eq!(
                settings.problems().is_empty(),
                (100..=900).contains(&weight),
                "{key} = {weight}"
            );
        }
    }
    let person = Person {
        font_weight: Some(400),
        font_weight_bold: Some(500),
        ..default
    };
    let normal = Look {
        font_weight: Some(300),
        ..Default::default()
    };
    let bold = Look {
        font_weight_bold: Some(600),
        ..Default::default()
    };
    let weights = |look: &Look| {
        let s = Settings::compose(&person, look);
        (s.font_weight, s.font_weight_bold)
    };
    assert_eq!(weights(&normal), (300, 500));
    assert_eq!(weights(&bold), (400, 600));
}

#[test]
fn minimum_contrast_defaults_off_and_validates_the_ratio() {
    let default: Person = serde_json::from_str("{}").unwrap();
    assert_eq!(default.minimum_contrast, 1.0);
    assert_eq!(Settings::default().minimum_contrast, 1.0);
    for ratio in [1.0, 1.6, 21.0, 0.0, 21.1] {
        let person: Person =
            serde_json::from_value(serde_json::json!({"minimum_contrast": ratio})).unwrap();
        let settings = Settings::compose(&person, &crate::layout::Look::default());
        assert_eq!(settings.minimum_contrast, ratio);
        assert_eq!(
            serde_json::to_value(person).unwrap()["minimum_contrast"],
            serde_json::json!(ratio)
        );
        assert_eq!(
            settings.problems().is_empty(),
            (1.0..=21.0).contains(&ratio)
        );
    }
}

#[test]
fn the_guide_explains_every_setting() {
    let all = Person {
        core: Some(String::new()),
        wsl: Some(String::new()),
        font: Some(String::new()),
        font_size: Some(1.0),
        font_weight: Some(400),
        font_weight_bold: Some(700),
        ui_font: Some(String::new()),
        clipboard_write: false,
        copy_on_select: false,
        notifications: NotificationDelivery::System,
        layouts: serde_json::json!({"example":{"compact":true}}),
        ..Person::default()
    };
    let keys: Vec<String> = serde_json::to_value(&all)
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    let guide = include_str!("../../../defaults/AGENTS.md");
    let section = guide
        .split("## The person")
        .nth(1)
        .and_then(|s| s.split("\n## ").next())
        .unwrap_or_default();
    let missing: Vec<&String> = keys
        .iter()
        .filter(|k| !section.contains(&format!("`{k}`")))
        .collect();
    assert!(
        missing.is_empty(),
        "defaults/AGENTS.md (## The person) doesn't explain: {missing:?}"
    );
}

#[test]
fn notification_delivery_round_trips_and_defaults_to_in_app() {
    let default = parse_person("{}").unwrap();
    assert_eq!(default.notifications, NotificationDelivery::InApp);
    assert_eq!(
        serde_json::to_value(default).unwrap().get("notifications"),
        None
    );

    let in_app = parse_person(r#"{"notifications":"in_app"}"#).unwrap();
    assert_eq!(in_app.notifications, NotificationDelivery::InApp);
    let system = parse_person(r#"{"notifications":"system"}"#).unwrap();
    assert_eq!(system.notifications, NotificationDelivery::System);
    assert_eq!(
        serde_json::to_value(system).unwrap()["notifications"],
        "system"
    );
}
