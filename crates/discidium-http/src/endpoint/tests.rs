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
