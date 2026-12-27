use crate::window::tests::*;

#[gpui::test]
fn initial_options_preserve_saved_clicks(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let authored = json!({
        "id":"root", "type":"row",
        "children":[{"id":"sidebar","type":"row","size":{"px":268},"children":[]}],
        "options":{"compact":{"kind":"switch","label":"Compact","default":false,
            "set":{"on":{"root":{"padding":6}}}}}
    });
    let (view, cx) = open_window(
        cx,
        "unused",
        "export default () => null;",
        json!({"id":"test","type":"row","children":[]}),
    );
    std::fs::write(
        crate::window::configuration::layouts::layout_path("main"),
        authored.to_string(),
    )
    .unwrap();
    let path = crate::window::configuration::layouts::state_path("main");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        crate::workspace::settings::path(),
        r#"{"layouts":{"main":{"compact":true}}}"#,
    )
    .unwrap();
    let mut old = authored.clone();
    old.as_object_mut().unwrap().remove("options");
    for saved in [old, authored.clone()] {
        std::fs::write(
            &path,
            json!({"file":saved,"nodes":{"sidebar":{"size":{"px":44}}}}).to_string(),
        )
        .unwrap();
        view.update_in(cx, |this, window, cx| {
            let fallback: crate::layout::Node = serde_json::from_value(authored.clone()).unwrap();
            this.layout_name = "main".into();
            this.file_chrome = fallback.clone();
            this.chrome = fallback;
            this.option_projection = None;
            this.written_state.clear();
            this.watched.settings = None;
            crate::mods::set_shared("layout".into(), json!("main"));
            this.load_initial_layout(window, cx);
            assert_eq!(
                this.shown_chrome().find("sidebar").unwrap().size,
                Some(crate::layout::Size::Px { px: 44.0 })
            );
            assert!(this.shown_chrome().padding.is_some());
            assert!(
                crate::window::configuration::layouts::read_state("main")
                    .nodes
                    .contains_key("sidebar")
            );
        });
    }
}

#[gpui::test]
fn initial_mods_see_saved_options_and_snapshot(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    std::fs::create_dir_all(crate::workspace::app_dir()).unwrap();
    std::fs::write(
            crate::workspace::settings::path(),
            r#"{"layouts":{"test":{"compact":true}},"telemetry":true,"updates":"auto","appearance":"light","theme":"paper"}"#,
        )
        .unwrap();
    std::fs::write(
        crate::keys::path(),
        r#"{"global":{"ctrl-shift-f8":"app.settings"}}"#,
    )
    .unwrap();
    let layout = json!({
        "id": "root", "type": "block", "content": {"mod": "init-probe"},
        "options": {"compact": {"kind": "switch", "label": "Compact", "default": false,
            "set": {"on": {"root": {"padding": 6}}}}}
    });
    let probe = r#"
import { View } from "gpui-kit";
import { keys, layoutOptions, machines, setShared, themes, telemetry, feedbackPreview, updates } from "herdr";
export default class Probe extends View {
  init() {
    const status = updates();
    setShared("init.inputs", {
      compact: layoutOptions().compact,
      shortcut: keys().find(binding => binding.keys === "ctrl-shift-f8")?.action,
      local: machines().some(machine => machine.name === null),
      themes: themes().map(({name, light}) => [name, light]),
      telemetry: telemetry(),
      feedback: feedbackPreview("fixture", "", 0),
      updates: [status.app.version, status.mode, status.checks, status.checking],
    });
  }
  render() { return null; }
}
"#;
    let (_, cx) = open_window(cx, "init-probe", probe, layout);
    cx.run_until_parked();
    assert_eq!(
        crate::mods::shared("init.inputs"),
        Some(json!({
            "compact": true, "shortcut": "app.settings", "local": true,
            "themes": [["graphite", false]],
            "telemetry": null,
            "feedback": {"available": false, "body": null},
            "updates": [env!("CARGO_PKG_VERSION"), "off", false, false]
        }))
    );
}

#[gpui::test]
fn option_layout_is_current_when_mods_start_and_floats_land(cx: &mut gpui::TestAppContext) {
    use gpui::{point, px};
    use serde_json::{Value, json};
    if !in_private_process(&[]) {
        return;
    }
    let script = r#"
import { View, div } from "gpui-kit";
import { layout, layoutOptions, props, setShared } from "herdr";
export default class Probe extends View {
  init() {
    const shown = layout();
    const meter = shown?.children?.find((node) => node.id === "meter");
    setShared("init." + props().key, [shown?.id, layoutOptions().meter, meter?.hidden === true]);
  }
  render() { return div().w(45).h(35); }
}
"#;
    let meter_mod = crate::workspace::mods_dir().join("meter-probe");
    std::fs::create_dir_all(&meter_mod).unwrap();
    std::fs::write(meter_mod.join("mod.json"), r#"{"place":"none"}"#).unwrap();
    std::fs::write(meter_mod.join("main.js"), script).unwrap();
    let source = json!({
        "id":"root", "type":"row", "background":"chrome",
        "options":{"meter":{"kind":"switch","label":"Meter","default":false,
            "set":{"on":{"meter":{"hidden":false,"size":{"px":100}}}}}},
        "floating":[{"id":"float","edge":"left","align":"center","content":{"mod":"option-probe","props":{"key":"float"}}}],
        "children":[
            {"id":"start","type":"block","content":{"mod":"option-probe","props":{"key":"startup"}}},
            {"id":"meter","type":"block","hidden":true,"content":{"mod":"meter-probe","props":{"key":"meter"}}}
        ]
    });
    let (view, cx) = open_window(cx, "option-probe", script, source.clone());
    cx.run_until_parked();
    assert_eq!(
        crate::mods::shared("init.startup"),
        Some(json!(["root", false, true]))
    );
    assert!(crate::mods::shared("init.meter").is_none());

    let set_meter = |cx: &mut gpui::VisualTestContext, on: bool| {
        std::fs::write(
            crate::workspace::settings::path(),
            json!({"layouts":{"test":{"meter":on},"alternate":{"meter":true}}}).to_string(),
        )
        .unwrap();
        view.update_in(cx, |this, window, cx| {
            this.watched.settings = None;
            this.reload_config(window, cx);
        });
        cx.run_until_parked();
    };
    set_meter(cx, true);
    assert_eq!(
        crate::mods::shared("init.meter"),
        Some(json!(["root", true, true]))
    );
    view.update_in(cx, |this, window, cx| {
        for name in [
            "layout.show",
            "layout.hide",
            "layout.toggle",
            "layout.resize",
        ] {
            let error = this
                .dispatch(name, &json!({"id":"meter","px":150}), false, window, cx)
                .unwrap_err();
            assert!(error.contains("layout option"));
        }
        assert!(this.resizable_divider(this.shown_chrome(), 0).is_none());
    });

    cx.update(|window, cx| window.draw(cx).clear(cx));
    view.update_in(cx, |this, window, cx| {
        let owner = this.bounds.borrow()["root"];
        let start = this.bounds.borrow()[&crate::window::input::floats::slot("float")].center();
        let end = point(owner.right() - px(1.0), owner.center().y);
        this.float_press("float", "root", start);
        this.float_move(end, true, cx);
        assert!(this.float_release(end, window, cx));
        assert_eq!(
            this.shown_chrome().floating[0].edge,
            crate::layout::Edge::Right
        );
        assert_eq!(this.file_chrome.floating[0].edge, crate::layout::Edge::Left);
        assert_eq!(
            crate::window::configuration::layouts::read_state("test").floats["float"].edge,
            Some(crate::layout::Edge::Right)
        );
    });

    set_meter(cx, false);
    view.update_in(cx, |this, window, cx| {
        this.run("layout.show", json!({"id":"meter"}), window, cx);
        assert!(!this.shown_chrome().find("meter").unwrap().hidden);
    });
    set_meter(cx, true);
    let retired = meter_mod.with_file_name(".meter-probe");
    std::fs::rename(&meter_mod, &retired).unwrap();
    view.update_in(cx, |this, window, cx| {
        this.sync_folders(window, cx);
        this.load_layout("test");
        this.sync_views(window, cx);
        assert!(this.shown_chrome().find("meter").unwrap().hidden);
        for name in ["layout.show", "layout.hide", "layout.toggle"] {
            assert_eq!(
                this.dispatch(name, &json!({"id":"meter"}), false, window, cx)
                    .unwrap_err(),
                "\"meter\" needs the mod meter-probe"
            );
        }
        assert_eq!(
            crate::window::configuration::layouts::read_state("test").nodes["meter"].hidden,
            Some(false)
        );
    });
    std::fs::rename(retired, meter_mod).unwrap();
    set_meter(cx, false);
    view.update_in(cx, |this, window, cx| {
        this.sync_folders(window, cx);
        assert!(!this.shown_chrome().find("meter").unwrap().hidden);
    });

    let mut alternate = source.clone();
    alternate["id"] = json!("alternate");
    let path = crate::window::configuration::layouts::layout_path("alternate");
    std::fs::write(&path, alternate.to_string()).unwrap();
    view.update_in(cx, |this, window, cx| {
        show_fixture(this, "alternate", window, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        crate::mods::shared("init.meter"),
        Some(json!(["alternate", true, true]))
    );

    alternate["options"]["meter"]["set"]["off"] =
        json!({"alternate":{"font_size":0,"background":"accent"}});
    std::fs::write(&path, alternate.to_string()).unwrap();
    view.update_in(cx, |this, window, cx| {
        this.check_layout_file(window, cx);
        assert!(!this.layout_file_ok);
        let shown = serde_json::to_value(this.shown_chrome()).unwrap();
        assert_eq!(shown["background"], "chrome");
        assert_eq!(shown["font_size"], Value::Null);
    });
}
