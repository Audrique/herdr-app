use crate::layout::{Axis, Node};
use serde_json::Value;

#[test]
fn layout_options_resolve_only_matching_values() {
    let source = serde_json::json!({
        "type": "row", "children": [],
        "options": {
            "compact": {"kind":"switch", "label":"Compact labels", "default":false},
            "detail": {"kind":"choice", "label":"Details", "default":"short", "choices":[
                {"value":"short","label":"Short"}, {"value":"full","label":"Full"}
            ]}
        }
    });
    let node: Node = serde_json::from_value(source.clone()).unwrap();
    assert_eq!(
        serde_json::to_value(&node).unwrap()["options"],
        source["options"]
    );
    assert_eq!(
        node.resolve_options(
            &serde_json::json!({"compact": true, "detail": "full", "unused": false})
        ),
        serde_json::json!({"compact": true, "detail": "full"})
    );
    assert_eq!(
        node.resolve_options(&serde_json::json!({"compact": "true", "detail": "retired"})),
        serde_json::json!({"compact": false, "detail": "short"})
    );
    assert_eq!(
        Node::container("empty", Axis::Row, vec![]).resolve_options(&Value::Null),
        serde_json::json!({})
    );
}

#[test]
fn known_options_keep_file_order_and_tolerate_new_fields() {
    let source = r#"{"type":"row","children":[],"options":{
        "zebra":{"kind":"switch","label":"Zebra","default":true,"future_field":42},
        "later":{"kind":"slider","whatever":true},
        "_two2":{"kind":"choice","label":"Two","default":"a","choices":[
            {"value":"a","label":"A","future_field":4},{"value":"b","label":"B"}
        ]}
    }}"#;
    let node: Node = serde_json::from_str(source).unwrap();
    assert_eq!(
        node.skipped_options().collect::<Vec<_>>(),
        [r#"option "later" skipped: unknown kind "slider""#]
    );
    assert_eq!(
        node.resolve_options(&Value::Null),
        serde_json::json!({"zebra":true, "_two2":"a"})
    );
    let raw = serde_json::to_value(&node).unwrap();
    let authored = raw["options"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    assert_eq!(authored, ["zebra", "later", "_two2"]);
    assert_eq!(raw["options"]["zebra"]["future_field"], 42);
}

#[test]
fn invalid_layout_options_reject_the_layout() {
    use serde_json::json;

    let switch = json!({"kind":"switch", "label":"Compact labels", "default":false});
    let choice = json!({"kind":"choice", "label":"Details", "default":"full", "choices":[
        {"value":"short","label":"Short"}, {"value":"full","label":"Full"}
    ]});
    for (field, value) in [
        ("kind", json!(false)),
        ("label", json!(" ")),
        ("default", json!(false)),
        ("default", json!("retired")),
        ("choices", json!([])),
        (
            "choices",
            json!([{"value":"full","label":"Full"}, {"value":"full","label":"Duplicate"}]),
        ),
    ] {
        let mut invalid = choice.clone();
        invalid[field] = value;
        let root =
            json!({"type":"row", "children":[], "options":{"valid":switch,"invalid":invalid}});
        let error = serde_json::from_value::<Node>(root).unwrap_err();
        assert!(error.to_string().contains("invalid"), "{error}");
    }
    for key in ["", "2", "2fast", "Mixed", "with-dash", "white space", "é"] {
        let invalid = json!({"type":"row", "children":[], "options":{(key):switch}});
        let error = serde_json::from_value::<Node>(invalid)
            .unwrap_err()
            .to_string();
        assert!(error.contains("must match ^[a-z_][a-z0-9_]*$"), "{error}");
    }
    let reserved = json!({"type":"row", "children":[], "options":{"__proto__":switch}});
    assert!(
        serde_json::from_value::<Node>(reserved)
            .unwrap_err()
            .to_string()
            .contains("reserved")
    );
    let row = json!({"type":"row", "children":[{"type":"row", "children":[], "options":{"nested": switch}}]});
    assert!(
        serde_json::from_value::<Node>(row)
            .unwrap_err()
            .to_string()
            .contains("root")
    );
}
