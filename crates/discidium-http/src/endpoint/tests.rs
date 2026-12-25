use super::*;

#[test]
fn keeps_major_parameters_in_route_keys() {
    assert_eq!(
        route_key(Method::Get, "/channels/123/messages/456?limit=50"),
        "GET/channels/123/messages/:id"
    );
    assert_eq!(
        route_key(Method::Post, "/guilds/9/members/10/roles/11"),
        "POST/guilds/9/members/:id/roles/:id"
    );
    assert_eq!(route_key(Method::Get, "/users/@me"), "GET/users/@me");
}

#[test]
fn builds_message_history_paths() {
    let endpoint = Endpoint::GetMessages {
        channel: ChannelId::new(5),
        before: Some(MessageId::new(9)),
        limit: 50,
    };
    assert_eq!(
        endpoint.path(Caller::User),
        "/channels/5/messages?before=9&limit=50"
    );
    assert_eq!(endpoint.method(Caller::User), Method::Get);
    assert_eq!(endpoint.body(Caller::User).unwrap(), None);
}

#[test]
fn encodes_reaction_emoji() {
    let endpoint = Endpoint::AddReaction {
        channel: ChannelId::new(1),
        message: MessageId::new(2),
        emoji: "👍".to_owned(),
    };
    assert_eq!(
        endpoint.path(Caller::User),
        "/channels/1/messages/2/reactions/%F0%9F%91%8D/@me?location=Message&type=0"
    );
    let custom = Endpoint::RemoveReaction {
        channel: ChannelId::new(1),
        message: MessageId::new(2),
        emoji: "blob:123".to_owned(),
    };
    assert_eq!(
        custom.path(Caller::User),
        "/channels/1/messages/2/reactions/blob:123/0/@me?location=Message&burst=false"
    );
    assert_eq!(custom.method(Caller::User), Method::Delete);
}

#[test]
fn encodes_search_queries() {
    let endpoint = Endpoint::SearchGuild {
        guild: GuildId::new(5),
        content: "borrow checker & you".to_owned(),
    };
    assert_eq!(
        endpoint.path(Caller::User),
        "/guilds/5/messages/search?content=borrow%20checker%20%26%20you"
    );
    assert_eq!(
        route_key(endpoint.method(Caller::User), &endpoint.path(Caller::User)),
        "GET/guilds/5/messages/search"
    );
}

#[test]
fn users_and_bots_get_the_requests_meant_for_them() {
    let join = Endpoint::JoinThread {
        thread: ChannelId::new(7),
    };
    assert_eq!(join.method(Caller::User), Method::Post);
    assert_eq!(
        join.path(Caller::User),
        "/channels/7/thread-members/@me?location=Banner"
    );
    assert_eq!(join.method(Caller::Bot), Method::Put);
    assert_eq!(join.path(Caller::Bot), "/channels/7/thread-members/@me");

    let react = Endpoint::RemoveReaction {
        channel: ChannelId::new(1),
        message: MessageId::new(2),
        emoji: "blob:123".to_owned(),
    };
    assert_eq!(
        react.path(Caller::Bot),
        "/channels/1/messages/2/reactions/blob:123/@me"
    );
}

#[test]
fn acks_only_mention_flags_that_changed() {
    let ack = |flags| {
        Endpoint::AckMessage {
            channel: ChannelId::new(1),
            message: MessageId::new(2),
            token: None,
            last_viewed: 4000,
            flags,
        }
        .body(Caller::User)
        .unwrap()
        .unwrap()
    };
    assert_eq!(ack(None), r#"{"token":null,"last_viewed":4000}"#);
    assert_eq!(
        ack(Some(1)),
        r#"{"token":null,"last_viewed":4000,"flags":1}"#
    );
}

#[test]
fn attachments_name_their_type() {
    let body = |filename: &str| {
        let body = Endpoint::CreateAttachment {
            channel: ChannelId::new(1),
            id: 0,
            filename: filename.to_owned(),
            size: 9,
        }
        .body(Caller::User)
        .unwrap()
        .unwrap();
        serde_json::from_str::<serde_json::Value>(&body).unwrap()["files"][0].clone()
    };
    assert_eq!(body("cat.png")["original_content_type"], "image/png");
    assert_eq!(body("cat.png")["file_size"], 9);
    assert_eq!(body("notes")["original_content_type"], "");
}

#[test]
fn call_requests_match_the_official_client() {
    let channel = ChannelId::new(7);
    let user = discidium_model::UserId::new(9);
    let sent = |endpoint: Endpoint| {
        (
            endpoint.method(Caller::User),
            endpoint.path(Caller::User),
            endpoint.body(Caller::User).unwrap(),
        )
    };
    assert_eq!(
        sent(Endpoint::GetCall { channel }),
        (Method::Get, "/channels/7/call".to_owned(), None)
    );
    let ring = |recipients| {
        sent(Endpoint::RingCall {
            channel,
            recipients,
        })
    };
    let ring_path = "/channels/7/call/ring".to_owned();
    assert_eq!(
        ring(None),
        (
            Method::Post,
            ring_path.clone(),
            Some(r#"{"recipients":null}"#.to_owned())
        )
    );
    assert_eq!(
        ring(Some(vec![user])),
        (
            Method::Post,
            ring_path,
            Some(r#"{"recipients":["9"]}"#.to_owned())
        )
    );
    let stop = |recipients| {
        sent(Endpoint::StopRinging {
            channel,
            recipients,
        })
    };
    assert_eq!(
        stop(None),
        (
            Method::Post,
            "/channels/7/call/stop-ringing".to_owned(),
            Some("{}".to_owned())
        )
    );
    assert_eq!(stop(Some(vec![user])).2.unwrap(), r#"{"recipients":["9"]}"#);
}
