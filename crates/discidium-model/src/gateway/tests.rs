use super::*;
use crate::ChannelKind;

#[test]
fn parses_hello() {
    let payload = Payload::parse(r#"{"op":10,"d":{"heartbeat_interval":41250},"s":null,"t":null}"#)
        .unwrap();
    assert_eq!(payload.opcode(), Opcode::Hello);
    let hello: Hello = payload.data().unwrap();
    assert_eq!(hello.heartbeat_interval, 41_250);
}

#[test]
fn parses_message_create() {
    let payload = Payload::parse(
        r#"{"op":0,"s":3,"t":"MESSAGE_CREATE","d":{"id":"2","channel_id":"3","guild_id":"4",
        "author":{"id":"5","username":"alice","global_name":"Alice"},"content":"hi",
        "timestamp":"2026-11-30T12:00:00.000000+00:00","nonce":"77","type":0,"future_field":1}}"#,
    )
    .unwrap();
    let Some(Event::MessageCreate(message)) = payload
        .t
        .as_deref()
        .zip(payload.d.as_deref())
        .map(|(name, data)| Event::parse(name, data).unwrap())
    else {
        panic!("not a message");
    };
    assert_eq!(message.content, "hi");
    assert_eq!(message.author.display_name(), "Alice");
    assert_eq!(message.nonce_str().as_deref(), Some("77"));
}

#[test]
fn keeps_unknown_events() {
    let data = RawValue::from_string(r#"{"x":1}"#.to_owned()).unwrap();
    let event = Event::parse("SOMETHING_NEW", &data).unwrap();
    assert_eq!(event.name(), "SOMETHING_NEW");
}

#[test]
fn reads_guilds_in_both_ready_shapes() {
    let ready: Ready = serde_json::from_str(
        r#"{"user":{"id":"1","username":"me"},"session_id":"abc",
        "guilds":[
          {"id":"10","name":"Flat","channels":[{"id":"11","type":0,"name":"general"}]},
          {"id":"20","properties":{"name":"Nested","icon":"hash"},"channels":[{"id":"21","type":4,"name":"cat"}]},
          {"id":"30","unavailable":true}
        ],
        "private_channels":[{"id":"40","type":1,"recipient_ids":["2"]}]}"#,
    )
    .unwrap();
    let names: Vec<_> = ready.guilds.iter().map(|g| g.name.as_deref()).collect();
    assert_eq!(names, [Some("Flat"), Some("Nested"), None]);
    let first = ready.guilds.first().unwrap();
    assert_eq!(first.channels.first().unwrap().guild_id, Some(first.id));
    assert!(ready.guilds.last().unwrap().unavailable);
    assert_eq!(
        ready.private_channels.first().unwrap().kind,
        ChannelKind::Dm
    );
}

#[test]
fn serializes_commands() {
    let presence = Command::PresenceUpdate(PresenceUpdate {
        since: None,
        activities: Vec::new(),
        status: Status::Idle,
        afk: false,
    });
    assert_eq!(
        presence.to_json().unwrap(),
        r#"{"op":3,"d":{"since":null,"activities":[],"status":"idle","afk":false}}"#
    );
    assert_eq!(
        Command::Heartbeat(Some(5)).to_json().unwrap(),
        r#"{"op":1,"d":5}"#
    );
}
