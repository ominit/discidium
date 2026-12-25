use super::*;

const GUILD: GuildId = GuildId::new(5);
const USER: UserId = UserId::new(9);

#[test]
fn a_ban_says_how_many_messages_to_delete() {
    let ban = ServerRequest::Ban {
        guild: GUILD,
        user: USER,
        delete_seconds: 3600,
    };
    assert_eq!(ban.method(), Method::Put);
    assert_eq!(ban.path(), "/guilds/5/bans/9");
    assert_eq!(ban.body(), Some(json!({ "delete_message_seconds": 3600 })));
}

#[test]
fn bans_continue_after_the_last_one_shown() {
    let first = ServerRequest::Bans {
        guild: GUILD,
        after: None,
    };
    assert_eq!(first.path(), "/guilds/5/bans?limit=1000");
    let next = ServerRequest::Bans {
        guild: GUILD,
        after: Some(USER),
    };
    assert_eq!(next.path(), "/guilds/5/bans?limit=1000&after=9");
}

#[test]
fn clearing_a_member_setting_sends_null() {
    for (change, body) in [
        (
            MemberChange::TimeOut(None),
            json!({ "communication_disabled_until": null }),
        ),
        (MemberChange::Nickname(None), json!({ "nick": null })),
        (MemberChange::Move(None), json!({ "channel_id": null })),
        (
            MemberChange::Move(Some(ChannelId::new(7))),
            json!({ "channel_id": "7" }),
        ),
    ] {
        let request = ServerRequest::ChangeMember {
            guild: GUILD,
            user: USER,
            change,
        };
        assert_eq!(request.body(), Some(body));
    }
}

#[test]
fn reasons_are_safe_in_a_header() {
    assert_eq!(
        encoded_reason(" spam: caf\u{e9}\n ").as_deref(),
        Some("spam%3A%20caf%C3%A9")
    );
    assert_eq!(encoded_reason("  "), None);
    assert_eq!(encoded_reason(&"a".repeat(600)).unwrap().len(), 512);
}
