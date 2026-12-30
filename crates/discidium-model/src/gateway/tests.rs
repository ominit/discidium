use super::*;
use crate::ChannelKind;

#[test]
fn parses_hello() {
    let payload =
        Payload::parse(r#"{"op":10,"d":{"heartbeat_interval":41250},"s":null,"t":null}"#).unwrap();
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
        r#"{"op":3,"d":{"status":"idle","since":0,"activities":[],"afk":false}}"#
    );
    assert_eq!(
        Command::Heartbeat(Some(5)).to_json().unwrap(),
        r#"{"op":1,"d":5}"#
    );
}

#[test]
fn reads_read_state_in_both_shapes() {
    let wrapped: Ready = serde_json::from_str(
        r#"{"user":{"id":"1","username":"me"},"session_id":"s",
        "read_state":{"version":3,"partial":false,"entries":[
          {"id":"10","last_message_id":"99","mention_count":2},
          {"id":"11","last_message_id":0,"read_state_type":1}
        ]},
        "user_guild_settings":{"entries":[{"guild_id":"5","muted":true,"channel_overrides":[{"channel_id":"10","muted":true}]}]}}"#,
    )
    .unwrap();
    let entries = &wrapped.read_state.0;
    assert_eq!(entries.len(), 2);
    assert_eq!(entries.first().unwrap().mention_count, Some(2));
    assert!(entries.last().unwrap().channel().is_none());
    assert!(wrapped.user_guild_settings.0.first().unwrap().muted);

    let listed: Ready = serde_json::from_str(
        r#"{"user":{"id":"1","username":"me"},"session_id":"s","read_state":[{"id":"10","last_message_id":"5"}]}"#,
    )
    .unwrap();
    assert_eq!(listed.read_state.0.len(), 1);
}

#[test]
fn skips_entries_that_do_not_parse() {
    let ready: Ready = serde_json::from_str(
        r#"{"user":{"id":"1","username":"me"},"session_id":"s",
        "guilds":[
          {"id":"10","name":"Good","channels":[{"id":"11","type":0},{"id":"oops","type":0},{"id":"12","type":0}]},
          {"id":"not-a-snowflake"},
          {"id":"20","name":"Also good","roles":[{"id":"20","permissions":"bad"}]}
        ],
        "private_channels":null,
        "users":[{"id":"2","username":"ok"},{"username":"missing id"}],
        "read_state":{"entries":[{"id":"11"},{"nope":true}]}}"#,
    )
    .unwrap();
    let guilds: Vec<_> = ready
        .guilds
        .iter()
        .map(|guild| guild.name.as_deref())
        .collect();
    assert_eq!(guilds, [Some("Good"), Some("Also good")]);
    assert_eq!(ready.guilds.first().unwrap().channels.len(), 2);
    assert!(ready.guilds.last().unwrap().roles.is_empty());
    assert!(ready.private_channels.is_empty());
    assert_eq!(ready.users.len(), 1);
    assert_eq!(ready.read_state.0.len(), 1);
}

#[test]
fn malformed_channels_and_read_marks_do_not_drop_their_neighbors() {
    let json = r#"{
        "user":{"id":"1","username":"me"},"session_id":"s",
        "guilds":[
            {"id":"10","channels":[{"id":"11","type":0},{"id":"bad","type":0},{"id":"12","type":0}],
             "threads":[null,{"id":"13","type":11,"parent_id":"11"}]},
            {"id":"20","channels":null,"threads":null}
        ],
        "read_state":{"entries":[{"id":"11"},false,{"id":"12"}]}
    }"#;
    let ready: Ready = serde_json::from_str(json).unwrap();
    let value = serde_json::from_str(json).unwrap();
    assert_eq!(serde_json::from_value::<Ready>(value).unwrap(), ready);
    assert_eq!(
        serde_json::from_reader::<_, Ready>(json.as_bytes()).unwrap(),
        ready
    );
    let [first, second] = ready.guilds.as_slice() else {
        panic!("expected two guilds");
    };
    assert!(second.channels.is_empty() && second.threads.is_empty());
    let ids: Vec<_> = first
        .channels
        .iter()
        .chain(&first.threads)
        .map(|channel| {
            assert_eq!(channel.guild_id, Some(first.id));
            channel.id.get()
        })
        .collect();
    assert_eq!(ids, [11, 12, 13]);
    let marks: Vec<_> = ready
        .read_state
        .0
        .iter()
        .map(|mark| mark.id.get())
        .collect();
    assert_eq!(marks, [11, 12]);
}

#[test]
fn reads_member_list_operations() {
    let data = RawValue::from_string(
        r#"{"guild_id":"1","id":"everyone","member_count":3,"online_count":2,"groups":[{"id":"online","count":2}],
        "ops":[
          {"op":"SYNC","range":[0,99],"items":[
            {"group":{"id":"online","count":2}},
            {"member":{"user":{"id":"5","username":"a"},"roles":[],"presence":{"status":"online"}}},
            {"member":{"broken":true}}
          ]},
          {"op":"INSERT","index":2,"item":{"group":{"id":"offline","count":1}}},
          {"op":"DELETE","index":4},
          {"op":"SOMETHING_NEW"}
        ]}"#
            .to_owned(),
    )
    .unwrap();
    let Event::MemberListUpdate(update) = Event::parse("GUILD_MEMBER_LIST_UPDATE", &data).unwrap()
    else {
        panic!("wrong event");
    };
    assert_eq!(update.ops.len(), 3);
    let Some(crate::ListOp::Sync { items, .. }) = update.ops.first() else {
        panic!("first op is a sync");
    };
    assert_eq!(items.len(), 2);
}
