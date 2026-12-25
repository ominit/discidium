use serde_json::json;

use super::*;

fn about(settings: Value) -> About {
    serde_json::from_value(json!({
        "name": "Test",
        "description": "Tests.",
        "settings": settings,
    }))
    .unwrap()
}

#[test]
fn values_fall_back_to_the_default_when_missing_or_wrong() {
    let about = about(json!([
        {"key": "loud", "label": "Loud", "type": "toggle", "default": true},
        {"key": "size", "label": "Size", "type": "choice", "default": "s", "options": [
            {"value": "s", "label": "Small"},
            {"value": "l", "label": "Large"},
        ]},
        {"key": "name", "label": "Name", "type": "text"},
    ]));
    let saved = |value: Value| serde_json::from_value(value).unwrap();
    let values = about.values(&saved(json!({"loud": "yes", "size": "xl", "extra": 1})));
    assert!(values.is_on("loud"));
    assert_eq!((values.text("size"), values.text("name")), ("s", ""));
    let values = about.values(&saved(json!({"loud": false, "size": "l", "name": "Ada"})));
    assert!(!values.is_on("loud"));
    assert_eq!((values.text("size"), values.text("name")), ("l", "Ada"));
}

#[test]
fn a_manifest_can_only_ask_for_what_outside_plugins_get() {
    let read = |reach: &str| serde_json::from_value::<Reach>(json!(reach));
    assert_eq!(read("outgoing").unwrap(), Reach::Outgoing);
    let error = read("status").unwrap_err().to_string();
    assert!(error.contains("composer"), "{error}");
    assert!(!error.contains("notifications"), "{error}");
}
