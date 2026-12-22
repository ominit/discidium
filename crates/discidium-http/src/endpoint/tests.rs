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
    assert_eq!(endpoint.path(), "/channels/5/messages?limit=50&before=9");
    assert_eq!(endpoint.method(), Method::Get);
    assert_eq!(endpoint.body().unwrap(), None);
}

#[test]
fn encodes_reaction_emoji() {
    let endpoint = Endpoint::AddReaction {
        channel: ChannelId::new(1),
        message: MessageId::new(2),
        emoji: "👍".to_owned(),
    };
    assert_eq!(
        endpoint.path(),
        "/channels/1/messages/2/reactions/%F0%9F%91%8D/@me"
    );
    let custom = Endpoint::RemoveReaction {
        channel: ChannelId::new(1),
        message: MessageId::new(2),
        emoji: "blob:123".to_owned(),
    };
    assert_eq!(
        custom.path(),
        "/channels/1/messages/2/reactions/blob:123/@me"
    );
    assert_eq!(custom.method(), Method::Delete);
}

#[test]
fn encodes_search_queries() {
    let endpoint = Endpoint::SearchGuild {
        guild: GuildId::new(5),
        content: "borrow checker & you".to_owned(),
    };
    assert_eq!(
        endpoint.path(),
        "/guilds/5/messages/search?content=borrow%20checker%20%26%20you"
    );
    assert_eq!(
        route_key(endpoint.method(), &endpoint.path()),
        "GET/guilds/5/messages/search"
    );
}
