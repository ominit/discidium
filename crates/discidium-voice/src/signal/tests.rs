use super::*;

#[test]
fn reads_the_messages_a_call_needs() {
    let signal = |text: &str| parse_text(text).unwrap().signal;
    assert_eq!(
        signal(r#"{"op":8,"d":{"v":9,"heartbeat_interval":13750.0}}"#),
        Signal::Hello {
            interval_ms: 13_750
        }
    );
    assert_eq!(
        signal(r#"{"op":5,"d":{"speaking":1,"ssrc":7,"user_id":"9"},"seq":3}"#),
        Signal::Speaking {
            user: UserId::new(9),
            ssrc: 7,
            on: true
        }
    );
    assert_eq!(
        signal(r#"{"op":12,"d":{"user_id":"9","audio_ssrc":7,"video_ssrc":0,"streams":[]}}"#),
        Signal::Video {
            user: UserId::new(9),
            audio: 7,
            streams: Vec::new()
        }
    );
    assert_eq!(
        signal(
            r#"{"op":12,"d":{"user_id":"9","audio_ssrc":7,"video_ssrc":8,"streams":[{"ssrc":8,"rtx_ssrc":9},{"ssrc":10}]}}"#
        ),
        Signal::Video {
            user: UserId::new(9),
            audio: 7,
            streams: vec![8, 10]
        }
    );
    assert_eq!(
        signal(r#"{"op":18,"d":{"flags":2,"user_id":"9"}}"#),
        Signal::Other(18)
    );
}

#[test]
fn reads_binary_messages() {
    assert_eq!(
        parse_binary(&[0, 5, 29, 0, 7, 1, 2, 3]).unwrap(),
        Received {
            sequence: Some(5),
            signal: Signal::Commit {
                transition: 7,
                message: vec![1, 2, 3]
            },
        }
    );
    assert!(parse_binary(&[0, 5]).is_err());
    assert!(parse_binary(&[0, 5, 30, 0]).is_err());
}

#[test]
fn asks_for_a_connection_the_way_the_web_client_does() {
    let sent: Value = serde_json::from_str(&select_webrtc("a=ice-ufrag:abcd", "id")).unwrap();
    assert_eq!(sent["op"], 1);
    assert_eq!(sent["d"]["protocol"], "webrtc");
    assert_eq!(sent["d"]["data"], sent["d"]["sdp"]);
    assert_eq!(sent["d"]["codecs"][0]["payload_type"], 111);
    assert_eq!(sent["d"]["codecs"][0]["rtx_payload_type"], Value::Null);
    let beat: Value = serde_json::from_str(&heartbeat(5, None)).unwrap();
    assert_eq!(beat["d"]["seq_ack"], -1);
}

#[test]
fn turning_video_away_keeps_audio() {
    let sent: Value = serde_json::from_str(&without_video(&[8, 10])).unwrap();
    assert_eq!(
        sent,
        json!({ "op": 15, "d": { "any": 100, "8": 0, "10": 0 } })
    );
}
