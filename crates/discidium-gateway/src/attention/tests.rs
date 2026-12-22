use super::*;

#[test]
fn a_heartbeat_covers_everything_since_the_last_one() {
    let mut activity = Activity::new(false);
    assert!(!activity.heartbeat(0).qos.active);
    assert!(activity.change(true));
    assert!(!activity.change(true));
    assert!(!activity.change(false));
    let beat = activity.heartbeat(7);
    assert_eq!((beat.seq, beat.qos.active), (7, true));
    assert_eq!(beat.qos.reasons, ["foregrounded"]);
    let beat = activity.heartbeat(8);
    assert!(!beat.qos.active);
    assert!(beat.qos.reasons.is_empty());
    assert!(!activity.heartbeat(9).qos.active);
}

#[test]
fn qos_tokens_match_the_protobuf_layout() {
    assert_eq!(qos_token(true, None), "CgIIAQ==");
    assert_eq!(qos_token(false, None), "CgA=");
    let derived = STANDARD.encode([7; 200]);
    let bytes = STANDARD.decode(qos_token(true, Some(&derived))).unwrap();
    assert_eq!(bytes.get(..7), Some(&[0x0a, 2, 8, 1, 0x12, 0xc8, 1][..]));
    assert_eq!(bytes.len(), 207);
    assert_eq!(qos_token(false, Some("not base64!")), "CgA=");
}
