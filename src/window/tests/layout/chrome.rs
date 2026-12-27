use crate::window::tests::*;

#[gpui::test]
fn traffic_light_dividers_start_below_the_toolbar(cx: &mut TestAppContext) {
    use std::{cell::Cell, rc::Rc};
    let mut layout: crate::layout::Node =
        serde_json::from_str(include_str!("../../../../defaults/layouts/main.json")).unwrap();
    let context = cx.add_empty_window();
    for (macos, titlebar, width, zoom, expected) in [
        (true, crate::layout::Titlebar::Layout, 44.0, 1.0, 46.0),
        (true, crate::layout::Titlebar::Layout, 90.0, 0.75, 46.0),
        (true, crate::layout::Titlebar::Layout, 60.0, 1.5, 0.0),
        (true, crate::layout::Titlebar::Layout, 60.0, 1.0, 46.0),
        (true, crate::layout::Titlebar::Layout, 76.0, 1.0, 46.0),
        (true, crate::layout::Titlebar::Layout, 268.0, 1.0, 0.0),
        (false, crate::layout::Titlebar::Layout, 44.0, 1.0, 0.0),
        (true, crate::layout::Titlebar::System, 44.0, 1.0, 0.0),
    ] {
        layout.titlebar = Some(titlebar);
        layout.children_mut().unwrap()[0].size = Some(crate::layout::Size::Px { px: width });
        let top = crate::window::input::dividers::traffic_light_divider_inset(
            &layout,
            crate::layout::Axis::Row,
            0,
            macos,
            zoom,
        );
        assert_eq!(top, expected);
        let bounds = Rc::new(Cell::new(gpui::Bounds::default()));
        let observed = bounds.clone();
        context.draw(
            point(px(0.0), px(0.0)),
            size(px(1.0), px(100.0)),
            move |_, _| {
                div()
                    .size_full()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        crate::window::input::dividers::separator_line(
                            true,
                            1.0,
                            gpui::rgb(0xffffff).into(),
                            top,
                        )
                        .child(
                            gpui::canvas(move |bounds, _, _| observed.set(bounds), |_, _, _, _| {})
                                .size_full(),
                        ),
                    )
            },
        );
        assert_eq!(bounds.get().origin.y, px(expected));
        assert_eq!(bounds.get().size.height, px(100.0 - expected));
    }
    layout.traffic_lights = None;
    assert_eq!(
        crate::window::input::dividers::traffic_light_divider_inset(
            &layout,
            crate::layout::Axis::Row,
            0,
            true,
            1.0
        ),
        0.0
    );
}

#[test]
fn main_stacks_the_visible_utility_only_when_the_minimum_widths_do_not_fit() {
    let mut layout = crate::workspace::main_layout();
    let fit =
        |root: &crate::layout::Node, width| crate::window::render::sheet_fit(root, width).unwrap();
    assert!(!fit(&layout, 520.).stacked);
    layout.find_mut("panel").unwrap().hidden = false;
    assert!(fit(&layout, 520.).stacked);
    assert!(fit(&layout, 680.).stacked);
    assert!(!fit(&layout, 800.).stacked);
    assert_eq!(fit(&layout, 260.).min_work, 216.);
    // A wider pane gap can change which layout fits at the same width.
    layout.find_mut("sheet").unwrap().gap = Some(12.);
    assert!(fit(&layout, 800.).stacked);
    layout.find_mut("sidebar").unwrap().hidden = true;
    layout.find_mut("sheet-left-margin").unwrap().hidden = false;
    assert!(!fit(&layout, 680.).stacked);
}

#[gpui::test]
fn mods_and_layouts_named_with_any_characters_render(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let name = "zz-probe.off";
    let probe = r#"import { View, div } from "gpui-kit";
export default class Probe extends View { render() { return div().child("probe"); } }
"#;
    let layout = json!({
        "id": "root", "type": "row",
        "children": [{"id": "block", "type": "block", "content": {"mod": name}}],
        "floating": [{"id": "float", "content": {"mod": name}}]
    });
    let (view, cx) = open_window(cx, name, probe, layout.clone());
    view.update_in(cx, |this, window, cx| {
        this.run("mod.open", json!({ "name": name }), window, cx)
    });
    cx.run_until_parked();
    std::fs::write(
        crate::workspace::app_dir().join("layouts/my.copy.json"),
        layout.to_string(),
    )
    .unwrap();
    view.update_in(cx, |this, window, cx| {
        this.load_layout("my.copy");
        this.sync_views(window, cx);
    });
    cx.run_until_parked();
    view.update(cx, |this, _| {
        assert_eq!(this.layout_name, "my.copy");
        let mounted: Vec<&str> = this
            .copies
            .iter()
            .filter(|(_, c)| c.inst.name == name && c.root.is_some())
            .map(|(slot, _)| slot.as_str())
            .collect();
        assert_eq!(mounted.len(), 3, "block, float and popup: {mounted:?}");
    });
    for (section, kind, value) in [
        ("mod:zz-probe.off", "mod", name),
        ("layout:my.copy", "layout", "my.copy"),
    ] {
        let bindings = cx
            .read(|app| {
                crate::keys::parse(
                    &json!({ (section): { "f6": "app.help" }, "global": { "f7": "app.help" } })
                        .to_string(),
                    app,
                )
            })
            .unwrap();
        assert_eq!(bindings.len(), 2);
        let predicate = gpui::KeyBindingContextPredicate::Equal(kind.into(), value.into());
        assert!(
            bindings
                .iter()
                .any(|binding| binding.predicate().as_deref() == Some(&predicate))
        );
    }
}

#[gpui::test]
fn docking_keeps_the_layouts_notification_and_menu_mods(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let layout = json!({
        "id": "root", "type": "row", "toast": "chosen", "terminal_menu": "chosen", "children": [],
        "titlebar": "none", "traffic_lights": [12, 24], "window_blur": true, "preview": "work.png",
        "link_handlers": ["chosen"]
    });
    let (view, cx) = open_window(cx, "chosen", "", layout);
    let check_handlers = |cx: &mut gpui::VisualTestContext| {
        view.update_in(cx, |this, window, cx| {
            assert_eq!(this.chrome.titlebar, Some(crate::layout::Titlebar::Layout));
            assert_eq!(this.chrome.traffic_lights, Some([12., 24.]));
            assert_eq!(this.chrome.preview.as_deref(), Some("work.png"));
            assert!(this.chrome.window_blur);
            assert_eq!(this.chrome.link_handlers, ["chosen"]);
            let id = crate::mods::new_overlay_id();
            this.open_overlay(id.clone(), json!({
                "kind": "toast", "notification": { "title": "After docking", "body": "Still chosen" }
            }), window, cx);
            assert_eq!(this.copies[&format!("overlay:{id}")].inst.name, "chosen");
            this.close_overlay(&id, window, cx);
            this.open_menu("tab", json!({}), None, window, cx);
            let id = this.overlays.last().unwrap().id.clone();
            assert_eq!(this.copies[&format!("overlay:{id}")].inst.name, "chosen");
            this.close_overlay(&id, window, cx);
        });
    };
    check_handlers(cx);
    let folder = crate::workspace::app_dir().join("mods/new-top");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("mod.json"), r#"{"place":"top"}"#).unwrap();
    std::fs::write(folder.join("main.js"), "").unwrap();
    view.update_in(cx, |this, window, cx| {
        this.sync_folders(window, cx);
        assert_eq!(this.chrome.axis(), Some(crate::layout::Axis::Column));
        assert!(this.chrome.walk().iter().any(|n| matches!(
            n.content(), Some(crate::layout::Content::Mod { name, .. }) if name == "new-top"
        )));
        this.save_layout_changes();
    });
    check_handlers(cx);
    view.update_in(cx, |this, window, cx| {
        this.load_layout("test");
        this.sync_views(window, cx);
    });
    check_handlers(cx);
}

#[test]
fn shipped_layouts_parse_and_show_what_they_promise() {
    let main = crate::workspace::main_layout();
    assert!(main.find("main").is_some() && main.find("sidebar").is_some());
    assert!(
        main.walk()
            .iter()
            .any(|n| matches!(n.content(), Some(crate::layout::Content::Tab { .. })))
    );
    assert_eq!(crate::workspace::SHIPPED, ["main"]);
    assert!(main.find("files").is_none());
    assert!(main.find("changes").is_none());
    assert!(main.find("prs").is_some());
    assert!(main.find("automations").is_some());
    assert!(main.find("tasks").is_some());
}
