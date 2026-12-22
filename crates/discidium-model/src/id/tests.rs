use super::*;

#[test]
fn parses_strings_and_integers() {
    let from_str: UserId = serde_json::from_str("\"80351110224678912\"").unwrap();
    let from_int: UserId = serde_json::from_str("80351110224678912").unwrap();
    assert_eq!(from_str, from_int);
    assert_eq!(from_str.get(), 80_351_110_224_678_912);
}

#[test]
fn serializes_as_a_string() {
    let id = UserId::new(42);
    assert_eq!(serde_json::to_string(&id).unwrap(), "\"42\"");
}

#[test]
fn round_trips_timestamps() {
    let id = MessageId::new(175_928_847_299_117_063);
    assert_eq!(id.timestamp_ms(), 1_462_015_105_796);
    let made = MessageId::from_timestamp_ms(1_462_015_105_796);
    assert_eq!(made.timestamp_ms(), 1_462_015_105_796);
}

#[test]
fn rejects_garbage() {
    assert!(serde_json::from_str::<UserId>("\"abc\"").is_err());
    assert!(serde_json::from_str::<UserId>("-1").is_err());
}
