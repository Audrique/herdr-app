use crate::window::tests::*;

#[gpui::test]
fn layout_round_trips_match_set_free_layouts(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !in_private_process(&[]) {
        return;
    }
    let script = r#"
import { View, div } from "gpui-kit";
import { layout, nextCommand, run, setShared } from "herdr";
export default class Probe extends View {
  init(_, cx) {
    cx.spawn(async () => {
      for (;;) {
        const command = await nextCommand();
        const tree = layout();
        setShared("roundtrip.input", tree);
        if (command === "resize") tree.children[2].size = {px: 300};
        if (command === "hide-detail") tree.children[2].children[0].hidden = true;
        if (command === "remove-pane") {
          delete tree.children[0].content.pane;
          delete tree.options.gap;
        }
        run("layout.set", { layout: tree });
      }
    });
  }
  render() { return div(); }
}
"#;
    let folder = crate::workspace::mods_dir().join("roundtrip-detail");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("mod.json"), r#"{"place":"none"}"#).unwrap();
    std::fs::write(folder.join("main.js"), "export default () => null;").unwrap();
    let source = json!({
        "id":"root", "type":"row", "background":"chrome",
        "children":[
            {"id":"main","type":"block","size":{"px":160},"content":{"tab":"active","pane":{"gap":1}}},
            {"id":"meter","type":"block","hidden":true,"content":{"mod":"roundtrip-detail"}},
            {"id":"panel","type":"row","hidden":true,"children":[
                {"id":"detail","type":"block","content":{"mod":"roundtrip-detail"}}
            ]},
            {"id":"probe","type":"block","content":{"mod":"roundtrip-probe"}}
        ],
        "options":{
            "gap":{"kind":"choice","label":"Gap","default":"off",
                "choices":[{"value":"off","label":"Off"},{"value":"4","label":"4"},{"value":"6","label":"6"}],
                "set":{
                    "4":{"main":{"size":{"px":240},"content":{"pane":{"gap":4}}}},
                    "6":{"main":{"size":{"px":280},"content":{"pane":{"gap":6}}}}
                }},
            "meter":{"kind":"switch","label":"Meter","default":false,
                "set":{"on":{"meter":{"hidden":false,"size":{"px":180}}}}}
        }
    });
    let (view, cx) = open_window(cx, "roundtrip-probe", script, source.clone());
    let strip_sets = |tree: &mut Value| {
        if let Some(options) = tree.get_mut("options").and_then(Value::as_object_mut) {
            for option in options.values_mut() {
                option.as_object_mut().unwrap().remove("set");
            }
        }
    };
    let seed =
        |cx: &mut gpui::VisualTestContext, name: &str, with_sets: bool, gap: &str, meter: bool| {
            let mut tree = source.clone();
            if !with_sets {
                strip_sets(&mut tree);
            }
            std::fs::write(
                crate::window::configuration::layouts::layout_path(name),
                tree.to_string(),
            )
            .unwrap();
            let state = crate::window::configuration::layouts::state_path(name);
            std::fs::create_dir_all(state.parent().unwrap()).unwrap();
            std::fs::write(
                state,
                r#"{"nodes":{"meter":{"hidden":false,"size":{"px":180}}}}"#,
            )
            .unwrap();
            view.update_in(cx, |this, window, cx| {
                this.person.layouts = json!({(name):{"gap":gap,"meter":meter}});
                this.load_layout(name);
                this.apply_look(window, cx);
                this.sync_views(window, cx);
                let expected = if with_sets {
                    gap.parse().unwrap_or(1.0)
                } else {
                    1.0
                };
                let shown = serde_json::to_value(this.shown_chrome()).unwrap();
                assert_eq!(shown["children"][0]["content"]["pane"]["gap"], expected);
            });
            cx.run_until_parked();
        };
    let send = |cx: &mut gpui::VisualTestContext, command: &str| {
        assert!(view.update(cx, |this, _| {
            this.send_mod_command("roundtrip-probe", command)
        }));
        cx.run_until_parked();
        let input = crate::mods::shared("roundtrip.input").unwrap();
        assert_eq!(input["children"][0]["content"]["pane"]["gap"], 1.0);
        assert_eq!(input["children"][0]["size"]["px"], 160.0);
        assert_eq!(input["children"][1]["size"]["px"], 180.0);
        assert_eq!(input["children"][1]["hidden"], Value::Null);
    };
    let persisted = |name| -> (Value, Value) {
        let tree = serde_json::from_str(
            &std::fs::read_to_string(crate::window::configuration::layouts::layout_path(name))
                .unwrap(),
        )
        .unwrap();
        let clicks =
            std::fs::read_to_string(crate::window::configuration::layouts::state_path(name))
                .ok()
                .map(|text| serde_json::from_str(&text).unwrap())
                .unwrap_or(Value::Null);
        (tree, clicks)
    };

    for name in ["test", "main"] {
        for gap in ["off", "4", "6"] {
            for meter in [false, true] {
                for command in ["unchanged", "resize", "hide-detail"] {
                    seed(cx, name, false, gap, meter);
                    send(cx, command);
                    let expected = persisted(name);
                    seed(cx, name, true, gap, meter);
                    send(cx, command);
                    let (mut tree, mut clicks) = persisted(name);
                    assert_eq!(tree["options"], source["options"]);
                    strip_sets(&mut tree);
                    if let Some(file) = clicks.get_mut("file") {
                        strip_sets(file);
                    }
                    assert_eq!((tree, clicks), expected, "{name} {gap} {meter} {command}");

                    // A personal write promotes the input clicks to the file.
                    // A shipped write leaves its authored bytes alone.
                    let (file, clicks) = expected;
                    if name == "test" {
                        assert_eq!(file["children"][1]["hidden"], Value::Null);
                        assert_eq!(file["children"][1]["size"]["px"], 180);
                        assert!(clicks.is_null());
                    } else {
                        assert_eq!(file["children"][1]["hidden"], true);
                        assert_eq!(clicks["nodes"]["meter"]["hidden"], false);
                        assert_eq!(clicks["nodes"]["meter"]["size"]["px"], 180.0);
                    }
                    if command == "hide-detail" {
                        let hidden = if name == "test" {
                            &file["children"][2]["children"][0]["hidden"]
                        } else {
                            &clicks["nodes"]["detail"]["hidden"]
                        };
                        assert_eq!(hidden, true);
                    }
                    if command == "resize" {
                        let width = if name == "test" {
                            &file["children"][2]["size"]["px"]
                        } else {
                            &clicks["nodes"]["panel"]["size"]["px"]
                        };
                        assert_eq!(width.as_f64(), Some(300.0));
                    }
                }
            }
        }
    }

    // A file-based preference change before an edit must not persist the
    // old selected width when removing a pane and its binding.
    seed(cx, "test", true, "4", true);
    std::fs::write(
        crate::workspace::settings::path(),
        r#"{"layouts":{"test":{"gap":"off"}}}"#,
    )
    .unwrap();
    view.update_in(cx, |this, window, cx| {
        this.watched.settings = None;
        this.reload_config(window, cx);
    });
    send(cx, "remove-pane");
    let (file, clicks) = persisted("test");
    assert_eq!(file["children"][0]["content"]["pane"], Value::Null);
    assert_eq!(file["children"][0]["size"]["px"], 160);
    assert!(clicks.is_null());

    seed(cx, "main", true, "6", true);
    view.update_in(cx, |this, window, cx| {
        this.run("layout.reset", json!({"name":"main"}), window, cx)
    });
    assert_eq!(
        std::fs::read_to_string(crate::window::configuration::layouts::layout_path("main"))
            .unwrap(),
        include_str!("../../../../defaults/layouts/main.json")
    );
    assert!(!crate::window::configuration::layouts::state_path("main").exists());
}

#[gpui::test]
fn a_saved_float_show_waits_for_its_missing_mod(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let mut source = json!({
        "id":"root", "type":"row",
        "options":{"compact":{"kind":"switch","label":"Compact","default":false,
            "set":{"on":{"root":{"padding":6}}}}},
        "children":[{"id":"owner","type":"row","children":[
            {"id":"probe","type":"block","content":{"mod":"float-owner"}}
        ],"floating":[{"id":"float","hidden":true,"content":{"mod":"optional-float"}}]}]
    });
    let state = crate::window::configuration::layouts::state_path("test");
    std::fs::create_dir_all(state.parent().unwrap()).unwrap();
    std::fs::write(&state, r#"{"floats":{"float":{"hidden":false}}}"#).unwrap();
    let script = r#"
import { View, div } from "gpui-kit";
import { layout, setShared } from "herdr";
export default class Probe extends View {
  init() { setShared("float.hidden", layout().children[0].floating[0].hidden === true); }
  render() { return div(); }
}
"#;
    let (view, cx) = open_window(cx, "float-owner", script, source.clone());
    cx.run_until_parked();
    assert_eq!(crate::mods::shared("float.hidden"), Some(json!(false)));
    let slot = crate::window::input::floats::slot("float");
    view.update(cx, |this, _| {
        assert!(!this.shown_chrome().find("owner").unwrap().hidden);
        assert!(this.shown_chrome().find("owner").unwrap().floating[0].hidden);
        assert!(!this.chrome.find("owner").unwrap().floating[0].hidden);
        assert!(!this.copies.contains_key(&slot));
        assert_eq!(
            crate::window::configuration::layouts::read_state("test").floats["float"].hidden,
            Some(false)
        );
    });
    source["options"]["owner"] = json!({"kind":"switch","label":"Owner","default":false,
            "set":{"off":{"owner":{"hidden":true}},"on":{"owner":{"hidden":false}}}});
    std::fs::write(
        crate::window::configuration::layouts::layout_path("test"),
        source.to_string(),
    )
    .unwrap();
    view.update_in(cx, |this, window, cx| this.check_layout_file(window, cx));
    let select = |cx: &mut gpui::VisualTestContext, on: bool| {
        std::fs::write(
            crate::workspace::settings::path(),
            json!({"layouts":{"test":{"owner":on}}}).to_string(),
        )
        .unwrap();
        view.update_in(cx, |this, window, cx| {
            this.watched.settings = None;
            this.reload_config(window, cx);
        });
        cx.run_until_parked();
    };
    select(cx, true);
    view.update(cx, |this, _| {
        let p = this.option_projection.as_ref().unwrap();
        assert!(p.tree.find("owner").unwrap().hidden);
        assert!(!this.copies.contains_key(&slot));
    });
    select(cx, false);
    let folder = crate::workspace::mods_dir().join("optional-float");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("mod.json"), r#"{"place":"none"}"#).unwrap();
    std::fs::write(folder.join("main.js"), script).unwrap();
    view.update_in(cx, |this, window, cx| this.sync_folders(window, cx));
    assert!(!view.update(cx, |this, _| this.copies.contains_key(&slot)));
    select(cx, true);
    view.update(cx, |this, _| {
        assert!(!this.shown_chrome().find("owner").unwrap().floating[0].hidden);
        assert!(this.copies.contains_key(&slot));
        assert_eq!(
            crate::window::configuration::layouts::read_state("test").floats["float"].hidden,
            Some(false)
        );
    });
}

#[gpui::test]
fn changing_options_keeps_the_mod_copy(cx: &mut gpui::TestAppContext) {
    use serde_json::Value;
    if !in_private_process(&[]) {
        return;
    }
    let probe = r#"
import { View, div } from "gpui-kit";
import { layout, layoutOptions, nextCommand, run, setShared } from "herdr";
export default class Probe extends View {
  init(_, cx) {
    this.initial = layoutOptions().compact;
    cx.spawn(async () => {
      for (;;) {
        const command = await nextCommand();
        if (command === "read") setShared("probe.options", [this.initial, this.latest]);
        if (command === "keys") setShared("probe.keys", Object.keys(layout().options));
        if (command === "round-trip") {
          const shown = layout();
          setShared("probe.keys", Object.keys(shown.options));
          shown.size = {px: 300};
          run("layout.set", {layout: shown});
        }
      }
    });
  }
  render() {
    this.latest = layoutOptions().compact;
    return div();
  }
}
"#;
    let source = r#"{"id":"probe","type":"block","content":{"mod":"probe"},"options":{
            "compact":{"kind":"switch","label":"Compact labels","default":false,"set":{"on":{"probe":{"padding":6}}}},
            "zebra":{"kind":"switch","label":"First written","default":true,"set":{"on":{"probe":{"radius":3}}},"future_field":1},
            "future":{"kind":"slider","label":"Future control"},
            "apple":{"kind":"switch","label":"Second written","default":false}
        }}"#;
    let (view, cx) = open_window(cx, "probe", probe, serde_json::from_str(source).unwrap());
    assert_eq!(
        view.update(cx, |this, _| this.shown_chrome().radius),
        Some(3.0)
    );
    let read = |cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        assert!(view.update(cx, |this, _| this.send_mod_command("probe", "read")));
        cx.run_until_parked();
        crate::mods::shared("probe.options").unwrap()
    };
    assert_eq!(read(cx), serde_json::json!([false, false]));
    // A personal mod can still read its declared options. The workspace
    // has no Look page or global zoom commands to drive this reload.
    let path = crate::workspace::settings::path();
    let text = r#"{"zoom":1.1,"layouts":{"test":{"compact":true,"unused":"preserved"}}}"#;
    std::fs::write(&path, text).unwrap();
    view.update_in(cx, |this, window, cx| {
        this.watched.settings = None;
        this.reload_config(window, cx);
        assert!((this.person.zoom - 1.1).abs() < 1e-5);
    });
    assert_eq!(read(cx), serde_json::json!([false, true]));
    assert_eq!(
        view.update(cx, |this, _| serde_json::to_value(this.shown_chrome())
            .unwrap())["padding"],
        6.0
    );
    assert!(view.update(cx, |this, _| this.chrome.padding.is_none()));
    assert_eq!(
        std::fs::read_to_string(crate::window::configuration::layouts::layout_path("test"))
            .unwrap(),
        serde_json::from_str::<Value>(source).unwrap().to_string()
    );
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        saved["layouts"]["test"],
        serde_json::json!({"compact":true,"unused":"preserved"})
    );
    assert!((saved["zoom"].as_f64().unwrap() - 1.1).abs() < 1e-5);

    let round_trip = |cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        assert!(view.update(cx, |this, _| this.send_mod_command("probe", "round-trip")));
        cx.run_until_parked();
        assert_eq!(
            crate::mods::shared("probe.keys").unwrap(),
            serde_json::json!(["compact", "zebra", "future", "apple"])
        );
    };
    round_trip(cx);
    let path = crate::window::configuration::layouts::layout_path("test");
    let mut written: Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(written["size"]["px"], 300);
    assert!(written.get("padding").is_none());
    assert_eq!(
        view.update(cx, |this, _| serde_json::to_value(this.shown_chrome())
            .unwrap())["padding"],
        6.0
    );
    assert_eq!(written["options"]["zebra"]["future_field"], 1);
    assert_eq!(written["options"]["future"]["kind"], "slider");
    let options = written["options"].as_object_mut().unwrap();
    assert_eq!(
        options.keys().map(String::as_str).collect::<Vec<_>>(),
        ["compact", "zebra", "future", "apple"]
    );
    let zebra = options.shift_remove("zebra").unwrap();
    options.insert("zebra".into(), zebra);
    std::fs::write(&path, written.to_string()).unwrap();
    cx.update(|window, cx| view.update(cx, |this, cx| this.check_layout_file(window, cx)));
    cx.run_until_parked();
    assert!(view.update(cx, |this, _| this.send_mod_command("probe", "keys")));
    cx.run_until_parked();
    assert_eq!(
        crate::mods::shared("probe.keys").unwrap(),
        serde_json::json!(["compact", "future", "apple", "zebra"])
    );

    let shipped = crate::window::configuration::layouts::layout_path("main");
    let shipped_text = source.replace(r#""default":false,"set""#, r#""default":true,"set""#);
    std::fs::write(&shipped, &shipped_text).unwrap();
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            show_fixture(this, "main", window, cx);
            assert_eq!(
                serde_json::to_value(this.shown_chrome()).unwrap()["padding"],
                6.0
            );
        })
    });
    round_trip(cx);
    assert_eq!(
        view.update(cx, |this, _| serde_json::to_value(&this.chrome).unwrap())["size"]["px"]
            .as_f64(),
        Some(300.0)
    );
    assert_eq!(std::fs::read_to_string(shipped).unwrap(), shipped_text);

    std::fs::write(
        crate::workspace::app_dir().join("layouts/no-options.json"),
        r#"{"id":"probe","type":"block","content":{"mod":"probe"}}"#,
    )
    .unwrap();
    cx.update(|window, cx| {
        view.update(cx, |this, cx| show_fixture(this, "no-options", window, cx))
    });
    assert_eq!(read(cx), serde_json::json!([null, null]));
}
