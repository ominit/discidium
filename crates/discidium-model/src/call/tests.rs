use serde_json::json;

use super::*;

fn read(value: serde_json::Value) -> CallUpdate {
    serde_json::from_str(&value.to_string()).unwrap()
}

#[test]
fn knows_who_rang_whom() {
    let call = read(json!({
        "channel_id": "5", "message_id": "6", "region": "x", "ringing": ["1", "2"],
        "ongoing_rings": {"1": "3", "2": null},
    }));
    let rings: Vec<_> = call.rings().into_iter().collect();
    assert_eq!(
        rings,
        [
            (UserId::new(1), Some(UserId::new(3))),
            (UserId::new(2), None),
        ]
    );
}

#[test]
fn falls_back_to_the_plain_list_of_rung_people() {
    let call = read(json!({"channel_id": "5", "ringing": ["1"]}));
    assert_eq!(call.rings().get(&UserId::new(1)), Some(&None));
    assert_eq!(call.message_id, None);
    assert!(read(json!({"channel_id": "5"})).rings().is_empty());
}

#[test]
fn tells_an_outage_from_an_ended_call() {
    let delete = |value: serde_json::Value| -> CallDelete {
        serde_json::from_str(&value.to_string()).unwrap()
    };
    assert!(delete(json!({"channel_id": "5", "unavailable": true})).is_outage());
    assert!(!delete(json!({"channel_id": "5", "unavailable": null})).is_outage());
    assert!(!delete(json!({"channel_id": "5"})).is_outage());
}
