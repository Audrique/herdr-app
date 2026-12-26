use crate::layout::Node;
use serde_json::{Value, json};

fn layout() -> Value {
    json!({
        "id": "root", "type": "row", "children": [
            {"id": "main", "type": "block", "content": {"tab": "active", "pane": {"gap": 1}}},
            {"id": "side", "type": "block", "hidden": true, "content": {"mod": "meter"}}
        ],
        "options": {
            "spacing": {"kind": "choice", "label": "Spacing", "default": "tight",
                "choices": [{"value": "tight", "label": "Tight"}, {"value": "wide", "label": "Wide"}],
                "set": {"wide": {"main": {"content": {"pane": {"gap": 6}}}}}},
            "meter": {"kind": "switch", "label": "Meter", "default": false,
                "set": {"on": {"side": {"hidden": false, "size": {"px": 160}}}}}
        }
    })
}

#[test]
fn sets_reject_unknown_nodes_and_nonvisual_or_invalid_fields() {
    for (sets, expected) in [
        (json!({"on": {"unknown": {"hidden": true}}}), "unknown node"),
        (
            json!({"on": {"side": {"content": {"mod": "another"}}}}),
            "content.mod",
        ),
        (json!({"on": {"root": {"children": []}}}), "children"),
        (json!({"on": {"side": {"type": "row"}}}), "type"),
        (
            json!({"maybe": {"side": {"hidden": false}}}),
            "unknown value",
        ),
        (json!({"on": {"root": {"theme": "ink"}}}), "field theme"),
        (
            json!({"on": {"root": {"font_size": 0, "background": "accent"}}}),
            "font_size",
        ),
        (json!({"on": {"root": {"gap": -1}}}), "gap"),
        (json!({"on": {"side": {"size": {"px": -60}}}}), "px"),
        (json!({"on": {"side": {"size": {"weight": 0}}}}), "weight"),
        (
            json!({"on": {"side": {"size": {"px": 60, "weight": 2}}}}),
            "size",
        ),
        (
            json!({"on": {"side": {"content": {"pane": {"gap": 4}}}}}),
            "requires an existing pane style",
        ),
        (
            json!({"on": {"main": {"content": {"pane": {"header": {"height": 10}}}}}}),
            "existing pane header",
        ),
    ] {
        let mut source = layout();
        source["options"]["meter"]["set"] = sets;
        let error = serde_json::from_value::<Node>(source)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("meter") && error.contains(expected),
            "{error}"
        );
    }
}

#[test]
fn selection_masks_clicks_and_missing_mods_only_block_values_that_reveal_them() {
    let authored: Node = serde_json::from_value(layout()).unwrap();
    let mut clicks = authored.clone();
    clicks.find_mut("side").unwrap().size = Some(crate::layout::Size::Px { px: 80.0 });
    let saved = json!({"spacing":"wide", "meter":true});
    let values = authored.resolve_options(&saved);
    clicks.find_mut("side").unwrap().hidden = false;
    let blocked = clicks
        .project_options(&authored, &values, |name| name != "meter")
        .unwrap();
    assert!(blocked.tree.find("side").unwrap().hidden);
    assert!(!clicks.find("side").unwrap().hidden);
    assert_eq!(
        serde_json::to_value(&blocked.tree).unwrap()["children"][0]["content"]["pane"]["gap"],
        6.0
    );

    let shown = clicks
        .project_options(&authored, &values, |_| true)
        .unwrap();
    assert!(!shown.tree.find("side").unwrap().hidden);
    assert_eq!(
        shown.tree.find("side").unwrap().size,
        Some(crate::layout::Size::Px { px: 160.0 })
    );
    let defaults = authored.resolve_options(&Value::Null);
    let off_missing = clicks
        .project_options(&authored, &defaults, |_| false)
        .unwrap();
    assert!(off_missing.tree.find("side").unwrap().hidden);
    let off = clicks
        .project_options(&authored, &defaults, |_| true)
        .unwrap();
    assert_eq!(off.tree, clicks);
}

#[test]
fn a_default_that_hides_a_missing_mod_blocks_switching_it_off() {
    let mut source = layout();
    source["children"][1]["hidden"] = json!(false);
    source["options"]["meter"]["default"] = json!(true);
    source["options"]["meter"]["set"] = json!({"on": {"side": {"hidden": true}}});
    let authored: Node = serde_json::from_value(source).unwrap();
    let values = authored.resolve_options(&json!({"meter": false}));
    let shown = authored
        .project_options(&authored, &values, |_| false)
        .unwrap();
    assert!(shown.tree.find("side").unwrap().hidden);
}

#[test]
fn availability_accounts_for_a_later_ancestor_option_and_a_saved_click() {
    let mut source = layout();
    let side = source["children"][1].take();
    source["children"][1] = json!({"id": "row", "type": "row", "hidden": true, "children": [side]});
    source["options"]["ancestor"] = json!({
        "kind":"switch","label":"Ancestor","default":false,
        "set":{"on":{"row":{"hidden":false}}}
    });
    let authored: Node = serde_json::from_value(source).unwrap();
    let mut clicked = authored.clone();
    clicked.find_mut("row").unwrap().hidden = false;
    let values = authored.resolve_options(&json!({"meter":true,"ancestor":true}));
    let shown = clicked
        .project_options(&authored, &values, |_| false)
        .unwrap();
    assert!(shown.tree.find("side").unwrap().hidden);
    assert!(!clicked.find("row").unwrap().hidden);

    let mut reversed = serde_json::to_value(&authored).unwrap();
    let options = reversed["options"].as_object_mut().unwrap();
    let meter = options.shift_remove("meter").unwrap();
    options.insert("meter".into(), meter);
    let reversed: Node = serde_json::from_value(reversed).unwrap();
    let mut reversed_clicks = reversed.clone();
    reversed_clicks.find_mut("row").unwrap().hidden = false;
    let again = reversed_clicks
        .project_options(&reversed, &values, |_| false)
        .unwrap();
    assert_eq!(again.tree.find("side"), shown.tree.find("side"));
    assert!(again.tree.find("side").unwrap().hidden);
}

#[test]
fn pane_corners_follow_the_selected_value() {
    let mut source = layout();
    source["options"]["spacing"]["set"]["wide"]["main"]["content"]["pane"]["corners"] =
        json!({"radii":[11,8,0,4.25],"outside":"chrome"});
    let authored: Node = serde_json::from_value(source.clone()).unwrap();
    let values = authored.resolve_options(&json!({"spacing":"wide"}));
    let shown = authored
        .project_options(&authored, &values, |_| true)
        .unwrap();
    let rounded = serde_json::to_value(&shown.tree).unwrap();
    assert_eq!(
        rounded["children"][0]["content"]["pane"]["corners"]["radii"],
        json!([11.0, 8.0, 0.0, 4.25])
    );
    let default = authored.resolve_options(&Value::Null);
    let off = authored
        .project_options(&authored, &default, |_| true)
        .unwrap();
    assert_eq!(off.tree, authored);
    source["options"]["spacing"]["set"]["wide"]["main"]["content"]["pane"]["corners"]["radii"][2] =
        json!(-1);
    assert!(
        serde_json::from_value::<Node>(source)
            .unwrap_err()
            .to_string()
            .contains("corner")
    );
}

#[test]
fn headers_remain_required_even_when_an_option_can_hide_their_owner() {
    let mut source = layout();
    source["children"][0]["hidden"] = json!(true);
    source["children"][0]["content"]["pane"]["header"] = json!({"content":{"mod":"pane-header"}});
    let authored: Node = serde_json::from_value(source).unwrap();
    assert_eq!(
        authored
            .mod_dependencies()
            .into_iter()
            .filter(|dep| !dep.optional)
            .map(|dep| dep.name)
            .collect::<Vec<_>>(),
        vec!["pane-header"]
    );
}

#[test]
fn explicit_off_supersedes_a_saved_show_click() {
    let mut source = layout();
    source["options"]["meter"]["set"]["off"] = json!({"side":{"hidden":true}});
    let authored: Node = serde_json::from_value(source).unwrap();
    let mut clicked = authored.clone();
    clicked.find_mut("side").unwrap().hidden = false;
    let shown = clicked
        .project_options(&authored, &authored.resolve_options(&Value::Null), |_| true)
        .unwrap();
    assert!(shown.tree.find("side").unwrap().hidden);
    assert!(shown.binds("side", "hidden"));
    assert!(!clicked.find("side").unwrap().hidden);
}
