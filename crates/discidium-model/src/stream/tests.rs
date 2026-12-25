use serde_json::json;

use super::*;

#[test]
fn stream_keys_read_and_write() {
    for text in ["guild:10:20:30", "call:20:30"] {
        let key: StreamKey = text.parse().unwrap();
        assert_eq!(key.to_string(), text);
        assert_eq!(
            (key.channel, key.owner),
            (ChannelId::new(20), UserId::new(30))
        );
        assert_eq!(serde_json::to_value(key).unwrap(), json!(text));
    }
    for text in ["", "test:30", "guild:10:20", "call:20:30:40", "call:a:b"] {
        assert!(text.parse::<StreamKey>().is_err(), "{text}");
    }
}

#[test]
fn stream_servers_hide_their_token() {
    let server: StreamServer = serde_json::from_value(json!({
        "stream_key": "call:20:30", "token": "secret", "guild_id": null, "endpoint": null,
    }))
    .unwrap();
    assert_eq!(server.endpoint, None);
    assert!(!format!("{server:?}").contains("secret"));
}
