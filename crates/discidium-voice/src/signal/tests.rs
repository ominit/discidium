use super::*;

#[test]
fn announces_the_negotiated_video_stream() {
    let ready = parse_text(
        r#"{"op":2,"d":{"ssrc":41,"streams":[
        {"ssrc":77,"rtx_ssrc":78,"quality":50,"rid":"50"},
        {"ssrc":1007,"rtx_ssrc":2048,"quality":100,"rid":"100"}
    ]}}"#,
    )
    .unwrap();
    let Signal::Ready(Some(stream)) = ready.signal else {
        unreachable!()
    };
    for (purpose, kind, speaking_flag, width, height, fps) in [
        (Purpose::Call, "video", 1, 640, 360, 15),
        (Purpose::Stream, "screen", 2, 1280, 720, 15),
        (Purpose::Stream, "screen", 2, 1920, 1080, 30),
        (Purpose::Stream, "screen", 2, 2560, 1440, 60),
    ] {
        let sent: Value =
            serde_json::from_str(&camera(&stream, purpose, width, height, fps)).unwrap();
        assert_eq!(
            sent,
            json!({"op":12,"d":{
                "audio_ssrc":41, "video_ssrc":1007, "rtx_ssrc":2048,
                "streams":[{"ssrc":1007,"rtx_ssrc":2048,"quality":100,"rid":"100",
                    "type":kind,"active":true,"max_bitrate":2_000_000,"max_framerate":fps,
                    "max_resolution":{"type":"fixed","width":width,"height":height}
                }]
            }})
        );
        let audio: Value = serde_json::from_str(&speaking(stream.audio, purpose, true)).unwrap();
        assert_eq!(audio["d"]["speaking"], speaking_flag);
    }
    let off: Value = serde_json::from_str(&no_camera(stream.audio)).unwrap();
    assert_eq!(
        off,
        json!({"op":12,"d":{"audio_ssrc":41,"video_ssrc":0,"rtx_ssrc":0,"streams":[]}})
    );
}

#[test]
fn never_guesses_a_send_ssrc() {
    for streams in [json!([]), json!([{"ssrc":0}]), json!([{"ssrc":7}])] {
        let message = json!({"op":2,"d":{"ssrc":7,"streams":streams}});
        assert_eq!(
            parse_text(&message.to_string()).unwrap().signal,
            Signal::Ready(None)
        );
    }
}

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
            layers: Vec::new()
        }
    );
    assert_eq!(
        signal(
            r#"{"op":12,"d":{"user_id":"9","audio_ssrc":7,"video_ssrc":8,"streams":[{"ssrc":8,"rtx_ssrc":99,"quality":100,"active":true},{"ssrc":10,"quality":50,"active":false}]}}"#
        ),
        Signal::Video {
            user: UserId::new(9),
            audio: 7,
            layers: vec![
                Layer {
                    ssrc: 8,
                    rtx: 99,
                    quality: 100,
                    active: true
                },
                Layer {
                    ssrc: 10,
                    rtx: 11,
                    quality: 50,
                    active: false
                }
            ]
        }
    );
    assert_eq!(
        signal(r#"{"op":12,"d":{"user_id":"9","audio_ssrc":7,"video_ssrc":8}}"#),
        Signal::Video {
            user: UserId::new(9),
            audio: 7,
            layers: vec![Layer {
                ssrc: 8,
                rtx: 9,
                quality: 100,
                active: true
            }]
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
    let video = |name: &str| {
        sent["d"]["codecs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|codec| codec["name"] == name)
            .unwrap()
    };
    assert_eq!(video("VP8")["encode"], true);
    assert_eq!(video("VP8")["payload_type"], VP8);
    assert_eq!(video("VP8")["rtx_payload_type"], VP8_RTX);
    assert_eq!(video("H264")["encode"], false);
    assert_eq!(video("H264")["decode"], true);
    let beat: Value = serde_json::from_str(&heartbeat(5, None)).unwrap();
    assert_eq!(beat["d"]["seq_ack"], -1);
}

#[test]
fn asks_only_for_the_video_on_screen() {
    let sent = |quality: &[(u32, u8)], pixels: &[(u32, f64)]| -> Value {
        let message = wants(&Wants {
            quality: quality.iter().copied().collect(),
            pixels: pixels.iter().copied().collect(),
        });
        serde_json::from_str(&message).unwrap()
    };
    assert_eq!(
        sent(&[(8, 0), (10, 0)], &[]),
        json!({ "op": 15, "d": { "any": 100, "8": 0, "10": 0 } })
    );
    assert_eq!(
        sent(&[(8, 0), (10, 50)], &[(10, 57_600.0)]),
        json!({ "op": 15, "d": {
            "any": 100, "8": 0, "10": 50, "pixelCounts": { "10": 57_600.0 }
        } })
    );
}
