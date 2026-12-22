use serde_json::json;

use super::*;

#[test]
fn redacts_secrets_at_any_depth() {
    let mut value = json!({
        "op": 2,
        "d": {"token": "secret", "properties": {"os": "Linux"}},
        "users": [{"email": "a@b.c", "phone": null, "username": "x"}],
    });
    value["d"]["qos_token"] = "secret".into();
    value["connected_accounts"] = json!([{"access_token": "secret", "name": "x"}]);
    redact(&mut value);
    assert_eq!(value["d"]["token"], REDACTED);
    assert_eq!(value["d"]["properties"]["os"], "Linux");
    assert_eq!(value["d"]["qos_token"], REDACTED);
    assert_eq!(value["connected_accounts"][0]["access_token"], REDACTED);
    assert_eq!(value["connected_accounts"][0]["name"], "x");
    assert_eq!(value["users"][0]["email"], REDACTED);
    assert_eq!(value["users"][0]["phone"], Value::Null);
}

#[test]
fn records_and_loads_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.jsonl");
    let recorder = Recorder::create(&path).unwrap();
    recorder.record(Traffic::GatewayConnected {
        url: "wss://gateway.example/?v=9&encoding=json",
    });
    recorder.record(Traffic::GatewaySent(r#"{"op":2,"d":{"token":"secret"}}"#));
    recorder.record(Traffic::GatewayReceived(
        r#"{"op":0,"s":1,"t":"READY","d":{"user":{"id":"1","username":"me","email":"me@example.com"}}}"#,
    ));
    recorder.record(Traffic::Http {
        method: "POST",
        path: "/channels/1/typing",
        request_body: None,
        status: 204,
        response_body: "",
    });
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("secret"));
    assert!(!text.contains("me@example.com"));

    let recording = Recording::load(&path).unwrap();
    assert_eq!(recording.entries.len(), 4);
    assert_eq!(
        recording.entries.first(),
        Some(&Entry::GatewayConnected {
            url: "wss://gateway.example/".to_owned()
        })
    );
    assert_eq!(recording.dispatches().count(), 1);
}

#[test]
fn the_demo_recording_parses() {
    let demo = Recording::demo();
    assert!(demo.dispatches().any(|payload| payload["t"] == "READY"));
    assert!(
        demo.entries
            .iter()
            .any(|entry| matches!(entry, Entry::Http { .. }))
    );
}
