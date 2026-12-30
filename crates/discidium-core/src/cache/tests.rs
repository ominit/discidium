use serde_json::{Value, json};

use discidium_model::GuildFolder;

use super::*;

pub(super) fn event(name: &str, data: &Value) -> Event {
    let raw = RawValue::from_string(data.to_string()).unwrap();
    Event::parse(name, &raw).unwrap()
}

pub(super) fn user(id: &str, name: &str) -> Value {
    json!({"id": id, "username": name})
}

pub(super) fn message(id: &str, channel: &str, author: &Value, content: &str) -> Value {
    json!({
        "id": id,
        "channel_id": channel,
        "author": author,
        "content": content,
        "timestamp": "2026-11-30T12:00:00+00:00",
    })
}

pub(super) fn ready() -> Event {
    event(
        "READY",
        &json!({
            "user": user("1", "me"),
            "session_id": "s",
            "users": [user("2", "friend"), user("3", "other")],
            "guilds": [{
                "id": "100",
                "properties": {"name": "Guild"},
                "channels": [
                    {"id": "110", "type": 4, "name": "Text Channels", "position": 1},
                    {"id": "111", "type": 0, "name": "general", "position": 0, "parent_id": "110"},
                    {"id": "112", "type": 2, "name": "voice", "position": 0, "parent_id": "110"},
                    {"id": "113", "type": 0, "name": "rules", "position": 5},
                    {"id": "114", "type": 0, "name": "memes", "position": 1, "parent_id": "110"},
                    {"id": "115", "type": 4, "name": "Archive", "position": 0},
                ],
            }],
            "private_channels": [
                {"id": "200", "type": 1, "recipient_ids": ["2"], "last_message_id": "5"},
                {"id": "201", "type": 3, "recipient_ids": ["2", "3"], "last_message_id": "9"},
            ],
        }),
    )
}

pub(super) fn ready_cache() -> Cache {
    let mut cache = Cache::default();
    cache.apply(&ready());
    cache
}

#[test]
fn orders_channels_like_the_official_client() {
    let cache = ready_cache();
    let names: Vec<(String, u8)> = cache
        .channel_entries(GuildId::new(100))
        .into_iter()
        .map(|entry| (entry.channel.name.clone().unwrap(), entry.depth))
        .collect();
    assert_eq!(
        names,
        [
            ("rules".to_owned(), 0),
            ("Archive".to_owned(), 0),
            ("Text Channels".to_owned(), 0),
            ("general".to_owned(), 1),
            ("memes".to_owned(), 1),
            ("voice".to_owned(), 1),
        ]
    );
}

#[test]
fn only_recipient_counts_resolved_users_and_prefers_inline_recipients() {
    let cache = ready_cache();
    let mut channel = cache.channel(ChannelId::new(201)).unwrap().clone();
    assert!(cache.only_recipient(&channel).is_none());
    channel.recipient_ids = vec![UserId::new(99), UserId::new(2)];
    assert_eq!(cache.only_recipient(&channel).unwrap().username, "friend");
    channel.recipients = vec![serde_json::from_value(user("4", "inline")).unwrap()];
    assert_eq!(cache.only_recipient(&channel).unwrap().username, "inline");
    assert_eq!(cache.channel_label(&channel), "inline");
}

#[test]
fn labels_private_channels_by_recipient() {
    let cache = ready_cache();
    let labels: Vec<String> = cache
        .private_channels()
        .into_iter()
        .map(|channel| cache.channel_label(channel))
        .collect();
    assert_eq!(labels, ["friend, other", "friend"]);
}

#[test]
fn moves_a_dm_up_when_a_message_arrives() {
    let mut cache = ready_cache();
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("50", "200", &user("2", "friend"), "hey"),
    ));
    let first = cache.private_channels().first().map(|channel| channel.id);
    assert_eq!(first, Some(ChannelId::new(200)));
}

#[test]
fn keeps_messages_sorted_and_deduplicated() {
    let mut cache = ready_cache();
    let author = user("2", "friend");
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("30", "111", &author, "c"),
    ));
    cache.merge_history(
        ChannelId::new(111),
        vec![
            serde_json::from_value(message("30", "111", &author, "c")).unwrap(),
            serde_json::from_value(message("20", "111", &author, "b")).unwrap(),
            serde_json::from_value(message("10", "111", &author, "a")).unwrap(),
        ],
        true,
    );
    let messages = cache.messages(ChannelId::new(111)).unwrap();
    let contents: Vec<&str> = messages
        .entries()
        .iter()
        .map(|entry| entry.message.content.as_str())
        .collect();
    assert_eq!(contents, ["a", "b", "c"]);
    assert!(messages.history_loaded && messages.reached_start);
    assert_eq!(messages.oldest_sent(), Some(MessageId::new(10)));
}

#[test]
fn older_pages_advance_past_capacity_without_overwriting_live_edits() {
    let mut cache = ready_cache();
    let channel = ChannelId::new(111);
    let author = user("2", "friend");
    let mut item: Message = serde_json::from_value(message("1", "111", &author, "old")).unwrap();
    let mut page = |ids: std::ops::RangeInclusive<u64>| {
        ids.rev()
            .map(|id| {
                item.id = MessageId::new(id);
                item.clone()
            })
            .collect()
    };
    let limit = u64::try_from(MESSAGES_PER_CHANNEL).unwrap();
    cache.merge_history(channel, page(4..=limit + 2), false);
    cache.apply(&event(
        "MESSAGE_UPDATE",
        &json!({"id": "4", "channel_id": "111", "content": "edited"}),
    ));
    cache.merge_history(channel, page(3..=4), false);
    cache.merge_history(channel, page(1..=2), true);

    let history = cache.messages(channel).unwrap();
    assert!(history.reached_start);
    assert!(history.detached);
    assert_eq!(history.oldest_sent(), Some(MessageId::new(1)));
    assert!(
        history
            .entries()
            .iter()
            .map(|e| e.message.id.get())
            .eq(1..=limit)
    );
    assert_eq!(
        history.get(MessageId::new(4)).unwrap().message.content,
        "edited"
    );
}

#[test]
fn applies_edits_and_deletes() {
    let mut cache = ready_cache();
    let author = user("2", "friend");
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("30", "111", &author, "old"),
    ));
    cache.apply(&event(
        "MESSAGE_UPDATE",
        &json!({"id": "30", "channel_id": "111", "content": "new", "edited_timestamp": "t"}),
    ));
    let entry = cache
        .messages(ChannelId::new(111))
        .unwrap()
        .entries()
        .front()
        .unwrap();
    assert_eq!(entry.message.content, "new");
    cache.apply(&event(
        "MESSAGE_DELETE",
        &json!({"id": "30", "channel_id": "111"}),
    ));
    assert!(
        cache
            .messages(ChannelId::new(111))
            .unwrap()
            .entries()
            .is_empty()
    );
}

#[test]
fn tracks_typing_until_the_message_lands() {
    let mut cache = ready_cache();
    cache.apply(&event(
        "TYPING_START",
        &json!({"channel_id": "111", "user_id": "2", "timestamp": 1}),
    ));
    cache.apply(&event(
        "TYPING_START",
        &json!({"channel_id": "111", "user_id": "1", "timestamp": 1}),
    ));
    let now = Instant::now();
    let typing: Vec<&str> = cache
        .typing(ChannelId::new(111), now)
        .into_iter()
        .map(|user| user.username.as_str())
        .collect();
    assert_eq!(typing, ["friend"]);
    assert!(
        cache
            .typing(ChannelId::new(111), now + Duration::from_secs(11))
            .is_empty()
    );
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("40", "111", &user("2", "friend"), "done"),
    ));
    assert!(cache.typing(ChannelId::new(111), now).is_empty());
}

#[test]
fn bot_guilds_fill_in_after_ready() {
    let mut cache = Cache::default();
    cache.apply(&event(
        "READY",
        &json!({"user": user("1", "bot"), "session_id": "s", "guilds": [{"id": "100", "unavailable": true}]}),
    ));
    assert!(cache.guild(GuildId::new(100)).unwrap().unavailable);
    cache.apply(&event(
        "GUILD_CREATE",
        &json!({"id": "100", "name": "Guild", "channels": [{"id": "111", "type": 0, "name": "general"}]}),
    ));
    let guild = cache.guild(GuildId::new(100)).unwrap();
    assert!(!guild.unavailable);
    assert_eq!(guild.name.as_deref(), Some("Guild"));
    assert_eq!(cache.channel_entries(GuildId::new(100)).len(), 1);
}

#[test]
fn removes_a_guild_and_its_channels() {
    let mut cache = ready_cache();
    cache.apply(&event("GUILD_DELETE", &json!({"id": "100"})));
    assert!(cache.guild(GuildId::new(100)).is_none());
    assert!(cache.channel(ChannelId::new(111)).is_none());
    assert_eq!(cache.guilds().count(), 0);
}

#[test]
fn reads_friend_presences_from_ready_supplemental() {
    let mut cache = ready_cache();
    cache.apply(&event(
        "READY_SUPPLEMENTAL",
        &json!({"merged_presences": {"friends": [
            {"user_id": "2", "status": "dnd", "client_status": {"mobile": "dnd"}}
        ], "guilds": []}}),
    ));
    let presence = cache.presence(UserId::new(2)).unwrap();
    assert_eq!(presence.status, Status::Dnd);
    assert_eq!(presence.client_status.mobile, Some(Status::Dnd));
}

#[test]
fn hides_channels_you_cannot_view() {
    let mut cache = Cache::default();
    let view = 1u64 << 10;
    cache.apply(&event(
        "READY",
        &json!({
            "user": user("1", "me"),
            "session_id": "s",
            "guilds": [{
                "id": "100",
                "name": "Guild",
                "roles": [
                    {"id": "100", "permissions": view.to_string()},
                    {"id": "200", "permissions": "0"},
                ],
                "channels": [
                    {"id": "110", "type": 4, "name": "Staff", "position": 0,
                     "permission_overwrites": [{"id": "100", "type": 0, "allow": "0", "deny": view.to_string()}]},
                    {"id": "111", "type": 0, "name": "staff-chat", "parent_id": "110",
                     "permission_overwrites": [{"id": "100", "type": 0, "allow": "0", "deny": view.to_string()}]},
                    {"id": "112", "type": 0, "name": "general", "position": 1},
                    {"id": "113", "type": 0, "name": "mods-only", "position": 2,
                     "permission_overwrites": [
                        {"id": "100", "type": 0, "allow": "0", "deny": view.to_string()},
                        {"id": "200", "type": 0, "allow": view.to_string(), "deny": "0"}
                     ]},
                ],
            }],
            "merged_members": [[{"user_id": "1", "roles": []}]],
        }),
    ));
    let names = |cache: &Cache| -> Vec<String> {
        cache
            .channel_entries(GuildId::new(100))
            .into_iter()
            .filter_map(|entry| entry.channel.name.clone())
            .collect()
    };
    assert_eq!(names(&cache), ["general"]);

    cache.apply(&event(
        "GUILD_MEMBER_UPDATE",
        &json!({"guild_id": "100", "user": user("1", "me"), "roles": ["200"]}),
    ));
    assert_eq!(names(&cache), ["general", "mods-only"]);
}

#[test]
fn history_arriving_before_the_gateway_does_not_swallow_an_unread_message() {
    let mut cache = ready_cache();
    let channel = ChannelId::new(200);
    let make = |body| message("70", "200", &user("2", "friend"), body);
    let newer = serde_json::from_value(make("edited")).unwrap();
    cache.merge_history(channel, vec![newer], false);
    let sent = event("MESSAGE_CREATE", &make("original"));
    cache.apply(&sent);
    cache.apply(&sent);
    assert_eq!(cache.mentions(channel), 1);
    assert!(cache.is_unread(cache.channel(channel).unwrap()));
    assert_eq!(
        cache.channel(channel).unwrap().last_message_id,
        Some(MessageId::new(70))
    );
    let messages = cache.messages(channel).unwrap().entries();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].message.content, "edited");
}

#[test]
fn tracks_unread_channels_and_mentions() {
    let mut cache = Cache::default();
    cache.apply(&event(
        "READY",
        &json!({
            "user": user("1", "me"),
            "session_id": "s",
            "guilds": [{"id": "100", "name": "Guild", "channels": [
                {"id": "111", "type": 0, "name": "general", "last_message_id": "50"},
                {"id": "112", "type": 0, "name": "quiet", "last_message_id": "40"},
                {"id": "113", "type": 0, "name": "muted", "last_message_id": "60"},
            ]}],
            "private_channels": [{"id": "200", "type": 1, "recipient_ids": ["2"], "last_message_id": "10"}],
            "users": [user("2", "friend")],
            "read_state": {"entries": [
                {"id": "111", "last_message_id": "30", "mention_count": 1},
                {"id": "112", "last_message_id": "40"},
                {"id": "113", "last_message_id": "10"},
            ]},
            "user_guild_settings": {"entries": [{"guild_id": "100", "channel_overrides": [{"channel_id": "113", "muted": true}]}]},
        }),
    ));
    let channel = |cache: &Cache, id: u64| cache.channel(ChannelId::new(id)).unwrap().clone();
    assert!(cache.is_unread(&channel(&cache, 111)));
    assert!(!cache.is_unread(&channel(&cache, 112)));
    assert!(cache.is_muted(&channel(&cache, 113)));
    assert_eq!(cache.guild_activity(GuildId::new(100)), (true, 1));

    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("70", "200", &user("2", "friend"), "hey"),
    ));
    assert!(cache.is_unread(&channel(&cache, 200)));
    assert_eq!(cache.mentions(ChannelId::new(200)), 1);

    assert_eq!(
        cache.mark_read(ChannelId::new(111)),
        Some(MessageId::new(50))
    );
    assert_eq!(cache.mark_read(ChannelId::new(111)), None);
    assert_eq!(cache.guild_activity(GuildId::new(100)), (false, 0));

    cache.apply(&event(
        "MESSAGE_ACK",
        &json!({"channel_id": "200", "message_id": "70", "mention_count": 0}),
    ));
    assert!(!cache.is_unread(&channel(&cache, 200)));
}

#[test]
fn your_own_messages_mark_the_channel_read() {
    let mut cache = ready_cache();
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("80", "111", &user("2", "friend"), "a"),
    ));
    assert!(cache.is_unread(cache.channel(ChannelId::new(111)).unwrap()));
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("81", "111", &user("1", "me"), "b"),
    ));
    assert!(!cache.is_unread(cache.channel(ChannelId::new(111)).unwrap()));
}

#[test]
fn keeps_the_lazy_member_list_in_sync() {
    let mut cache = ready_cache();
    let member = |id: &str, status: &str| json!({"member": {"user": user(id, &format!("user{id}")), "roles": [], "presence": {"status": status}}});
    cache.apply(&event(
        "GUILD_MEMBER_LIST_UPDATE",
        &json!({"guild_id": "100", "id": "everyone", "ops": [
            {"op": "SYNC", "range": [0, 99], "items": [
                {"group": {"id": "online", "count": 2}},
                member("2", "online"),
                member("3", "dnd"),
            ]},
        ]}),
    ));
    let names = |cache: &Cache| -> Vec<String> {
        cache
            .member_list(GuildId::new(100))
            .into_iter()
            .map(|item| match item {
                discidium_model::ListItem::Group(group) => format!("[{}]", group.id),
                discidium_model::ListItem::Member(member) => member.user.username.clone(),
            })
            .collect()
    };
    assert_eq!(names(&cache), ["[online]", "user2", "user3"]);
    assert_eq!(cache.presence(UserId::new(3)).unwrap().status, Status::Dnd);

    cache.apply(&event(
        "GUILD_MEMBER_LIST_UPDATE",
        &json!({"guild_id": "100", "id": "everyone", "ops": [
            {"op": "DELETE", "index": 1},
            {"op": "INSERT", "index": 2, "item": {"group": {"id": "offline", "count": 1}}},
            {"op": "INSERT", "index": 3, "item": member("4", "offline")},
            {"op": "UPDATE", "index": 1, "item": member("3", "idle")},
        ]}),
    ));
    assert_eq!(names(&cache), ["[online]", "user3", "[offline]", "user4"]);
    assert_eq!(cache.presence(UserId::new(3)).unwrap().status, Status::Idle);
}

#[test]
fn bots_group_the_people_they_can_see() {
    let mut cache = Cache::default();
    cache.set_bot_access(BotAccess {
        members: true,
        presences: true,
    });
    let guild = GuildId::new(100);
    let mut bot = user("1", "bot");
    bot["bot"] = json!(true);
    cache.apply(&event(
        "READY",
        &json!({"user": bot, "session_id": "s", "guilds": [{"id": "100", "unavailable": true}]}),
    ));
    cache.apply(&event(
        "GUILD_CREATE",
        &json!({"id": "100", "name": "Guild", "channels": [], "member_count": 4,
            "roles": [{"id": "7", "name": "Mods", "position": 2, "hoist": true}],
            "members": [{"user": bot, "roles": []}],
        }),
    ));
    assert!(cache.ask_members(guild));
    assert!(!cache.ask_members(guild), "asked once");
    cache.apply(&event(
        "GUILD_MEMBERS_CHUNK",
        &json!({"guild_id": "100", "chunk_index": 0, "chunk_count": 1,
            "members": [
                {"user": bot, "roles": []},
                {"user": user("2", "zoe"), "roles": ["7"]},
                {"user": user("3", "amy"), "roles": ["7"]},
                {"user": user("4", "bob"), "roles": []},
            ],
            "presences": [
                {"user": {"id": "1"}, "status": "online"},
                {"user": {"id": "2"}, "status": "online"},
                {"user": {"id": "3"}, "status": "idle"},
            ],
        }),
    ));
    let names = |cache: &Cache| -> Vec<String> {
        cache
            .member_list(guild)
            .into_iter()
            .map(|item| match item {
                discidium_model::ListItem::Group(group) => {
                    format!("[{} {}]", group.id, group.count)
                }
                discidium_model::ListItem::Member(member) => member.user.username.clone(),
            })
            .collect()
    };
    assert_eq!(
        names(&cache),
        [
            "[7 2]",
            "amy",
            "zoe",
            "[online 1]",
            "bot",
            "[offline 1]",
            "bob"
        ]
    );
    assert_eq!(
        cache.member_counts(guild),
        Some(MemberCounts {
            online: 3,
            total: 4
        })
    );
    cache.apply(&event(
        "PRESENCE_UPDATE",
        &json!({"user": {"id": "2"}, "status": "offline", "guild_id": "100"}),
    ));
    cache.apply(&event(
        "GUILD_MEMBER_REMOVE",
        &json!({"guild_id": "100", "user": user("4", "bob")}),
    ));
    assert_eq!(
        names(&cache),
        ["[7 1]", "amy", "[online 1]", "bot", "[offline 1]", "zoe"]
    );
}

#[test]
fn a_direct_message_opens_the_conversation_for_a_bot() {
    let mut cache = Cache::default();
    cache.set_bot_access(BotAccess {
        members: false,
        presences: false,
    });
    let mut bot = user("1", "bot");
    bot["bot"] = json!(true);
    cache.apply(&event("READY", &json!({"user": bot, "session_id": "s"})));
    cache.apply(&event(
        "MESSAGE_CREATE",
        &json!({"id": "900", "channel_id": "50", "author": user("2", "ada"), "content": "hi",
            "timestamp": "2026-11-30T18:04:00.000000+00:00", "type": 0}),
    ));
    let channels = cache.private_channels();
    assert_eq!(channels.len(), 1);
    assert_eq!(cache.recipients(channels[0])[0].username, "ada");
    assert_eq!(cache.mentions(ChannelId::new(50)), 1);
}

fn thread_names(cache: &Cache) -> Vec<(String, u8)> {
    cache
        .channel_entries(GuildId::new(100))
        .into_iter()
        .filter(|entry| entry.channel.kind.is_thread())
        .map(|entry| (entry.channel.name.clone().unwrap(), entry.depth))
        .collect()
}

fn thread(id: &str, name: &str) -> Value {
    json!({"id": id, "type": 11, "guild_id": "100", "parent_id": "111", "name": name, "owner_id": "2"})
}

#[test]
fn lists_joined_threads_under_their_parent() {
    let mut cache = ready_cache();
    let mut joined = thread("120", "joined");
    joined["member"] = json!({"id": "120", "user_id": "1"});
    let mut archived = thread("122", "archived");
    archived["member"] = json!({"id": "122", "user_id": "1"});
    archived["thread_metadata"] = json!({"archived": true});
    cache.apply(&event(
        "THREAD_LIST_SYNC",
        &json!({"guild_id": "100", "threads": [joined, thread("121", "unjoined"), archived]}),
    ));
    let entries: Vec<String> = cache
        .channel_entries(GuildId::new(100))
        .into_iter()
        .map(|entry| entry.channel.name.clone().unwrap())
        .collect();
    let general = entries.iter().position(|name| name == "general").unwrap();
    assert_eq!(entries.get(general + 1).map(String::as_str), Some("joined"));
    assert_eq!(thread_names(&cache), vec![("joined".to_owned(), 2)]);
}

#[test]
fn orphaned_channels_follow_categories_and_keep_their_threads_in_order() {
    let mut cache = ready_cache();
    cache.apply(&event(
        "CHANNEL_DELETE",
        &json!({"id": "110", "type": 4, "guild_id": "100"}),
    ));
    for id in ["121", "120"] {
        let mut mine = thread(id, id);
        mine["owner_id"] = json!("1");
        cache.apply(&event("THREAD_CREATE", &mine));
    }
    let entries: Vec<_> = cache
        .channel_entries(GuildId::new(100))
        .into_iter()
        .map(|row| (row.channel.id.get(), row.depth))
        .collect();
    assert_eq!(
        entries,
        [
            (113, 0),
            (115, 0),
            (111, 0),
            (120, 1),
            (121, 1),
            (114, 0),
            (112, 0)
        ]
    );
}

#[test]
fn follows_thread_membership_changes() {
    let mut cache = ready_cache();
    let mut mine = thread("120", "mine");
    mine["owner_id"] = json!("1");
    cache.apply(&event("THREAD_CREATE", &mine));
    cache.apply(&event("THREAD_CREATE", &thread("121", "theirs")));
    assert_eq!(thread_names(&cache), vec![("mine".to_owned(), 2)]);

    cache.apply(&event(
        "THREAD_MEMBER_UPDATE",
        &json!({"id": "121", "user_id": "1", "guild_id": "100"}),
    ));
    cache.apply(&event(
        "THREAD_MEMBERS_UPDATE",
        &json!({"id": "120", "guild_id": "100", "member_count": 1, "removed_member_ids": ["1"]}),
    ));
    assert_eq!(thread_names(&cache), vec![("theirs".to_owned(), 2)]);

    let mut archived = thread("121", "theirs");
    archived["thread_metadata"] = json!({"archived": true, "locked": false});
    cache.apply(&event("THREAD_UPDATE", &archived));
    assert!(thread_names(&cache).is_empty());

    cache.apply(&event(
        "THREAD_DELETE",
        &json!({"id": "121", "type": 11, "guild_id": "100", "parent_id": "111"}),
    ));
    assert!(cache.channel(ChannelId::new(121)).is_none());
}

#[test]
fn leaving_a_thread_survives_updates_and_other_members_do_not_join_it_for_me() {
    let mut cache = ready_cache();
    let mut mine = thread("120", "mine");
    mine["owner_id"] = json!("1");
    mine["member"] = json!({"id":"120", "user_id":"1"});
    cache.apply(&event("THREAD_CREATE", &mine));
    cache.apply(&event(
        "THREAD_MEMBERS_UPDATE",
        &json!({"id":"120", "guild_id":"100", "removed_member_ids":["1"]}),
    ));
    mine.as_object_mut().unwrap().remove("member");
    cache.apply(&event("THREAD_UPDATE", &mine));
    assert!(thread_names(&cache).is_empty());
    let mut other = thread("121", "other");
    other["member"] = json!({"id":"121", "user_id":"2"});
    cache.apply(&event(
        "THREAD_LIST_SYNC",
        &json!({"guild_id":"100", "threads":[mine, other], "members":[{"id":"120", "user_id":"2"}]}),
    ));
    assert!(thread_names(&cache).is_empty());
}

#[test]
fn a_thread_list_sync_drops_threads_that_ended() {
    let mut cache = ready_cache();
    let mut first = thread("120", "first");
    first["member"] = json!({"id": "120", "user_id": "1"});
    cache.apply(&event("THREAD_CREATE", &first));
    let mut second = thread("121", "second");
    second["member"] = json!({"id": "121", "user_id": "1"});
    cache.apply(&event(
        "THREAD_LIST_SYNC",
        &json!({"guild_id": "100", "channel_ids": ["111"], "threads": [second]}),
    ));
    assert_eq!(thread_names(&cache), vec![("second".to_owned(), 2)]);
    assert!(
        cache
            .channel(ChannelId::new(120))
            .is_some_and(Channel::is_archived)
    );
}

#[test]
fn arranges_the_rail_by_folders() {
    let settings = UserSettings {
        folders: Some(vec![
            GuildFolder {
                id: None,
                name: None,
                color: None,
                guilds: vec![GuildId::new(302)],
            },
            GuildFolder {
                id: Some(9),
                name: Some("Games".to_owned()),
                color: None,
                guilds: vec![GuildId::new(300), GuildId::new(999), GuildId::new(301)],
            },
            GuildFolder {
                id: Some(10),
                name: None,
                color: None,
                guilds: vec![GuildId::new(998)],
            },
        ]),
        custom_status: Some("away for lunch".to_owned()),
        ..UserSettings::default()
    };
    let guild =
        |id: &str| json!({"id": id, "properties": {"name": format!("g{id}")}, "channels": []});
    let mut cache = Cache::default();
    cache.apply(&event(
        "READY",
        &json!({
            "user": user("1", "me"),
            "session_id": "s",
            "guilds": [guild("300"), guild("301"), guild("302"), guild("303")],
            "user_settings_proto": settings.to_proto(),
        }),
    ));
    let shape: Vec<String> = cache
        .rail()
        .into_iter()
        .map(|entry| match entry {
            RailEntry::Guild(guild) => guild.id.to_string(),
            RailEntry::Folder { folder, guilds } => format!(
                "{}[{}]",
                folder.name.clone().unwrap_or_default(),
                guilds
                    .iter()
                    .map(|guild| guild.id.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        })
        .collect();
    assert_eq!(shape, ["303", "302", "Games[300,301]"]);
    assert_eq!(cache.custom_status(), Some("away for lunch"));

    let moved = UserSettings {
        folders: Some(vec![GuildFolder {
            id: None,
            name: None,
            color: None,
            guilds: vec![
                GuildId::new(301),
                GuildId::new(300),
                GuildId::new(302),
                GuildId::new(303),
            ],
        }]),
        custom_status: None,
        ..UserSettings::default()
    };
    cache.apply(&event(
        "USER_SETTINGS_PROTO_UPDATE",
        &json!({"settings": {"type": 1, "proto": moved.to_proto()}, "partial": true}),
    ));
    assert_eq!(cache.rail().len(), 4);
    assert_eq!(cache.custom_status(), Some("away for lunch"));
}

#[test]
fn messages_without_member_data_refresh_the_author_and_keep_guild_details() {
    let mut cache = ready_cache();
    let id = UserId::new(2);
    let key = (GuildId::new(100), id);
    let mut first = message("10", "111", &user("2", "friend"), "hello");
    first["member"] = json!({"nick": "Buddy", "roles": ["501"]});
    cache.apply(&event("MESSAGE_CREATE", &first));

    let mut author = user("2", "renamed");
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("11", "111", &author, "hi"),
    ));
    assert_eq!(cache.user(id).unwrap().username, "renamed");

    author["avatar"] = json!("new_avatar");
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("12", "111", &author, "bye"),
    ));
    assert_eq!(
        cache.user(id).unwrap().avatar.as_deref(),
        Some("new_avatar")
    );
    let member = cache.guild_members.get(&key).unwrap();
    assert_eq!(member.nick.as_deref(), Some("Buddy"));
    assert_eq!(member.roles, [RoleId::new(501)]);
}

#[test]
fn an_unchanged_author_can_change_nickname_and_roles_independently() {
    let mut cache = ready_cache();
    let key = (GuildId::new(100), UserId::new(2));
    let author = user("2", "friend");
    let send = |cache: &mut Cache, id: &str, member: Value| {
        let mut sent = message(id, "111", &author, "hello");
        sent["member"] = member;
        cache.apply(&event("MESSAGE_CREATE", &sent));
    };

    send(&mut cache, "10", json!({"nick": "Buddy", "roles": ["501"]}));
    send(&mut cache, "11", json!({"nick": "Pal", "roles": ["501"]}));
    let member = cache.guild_members.get(&key).unwrap();
    assert_eq!(member.nick.as_deref(), Some("Pal"));
    assert_eq!(member.roles, [RoleId::new(501)]);

    send(&mut cache, "12", json!({"nick": "Pal", "roles": ["502"]}));
    let member = cache.guild_members.get(&key).unwrap();
    assert_eq!(member.nick.as_deref(), Some("Pal"));
    assert_eq!(member.roles, [RoleId::new(502)]);

    send(&mut cache, "13", json!({"nick": null, "roles": []}));
    assert_eq!(cache.guild_members.get(&key), Some(&GuildMember::default()));
}

#[test]
fn knows_member_nicknames_role_colors_and_role_mentions() {
    let mut cache = Cache::default();
    cache.apply(&event(
        "READY",
        &json!({
            "user": user("1", "me"),
            "session_id": "s",
            "guilds": [{
                "id": "100",
                "properties": {"name": "Guild"},
                "channels": [{"id": "111", "type": 0, "name": "general"}],
                "roles": [
                    {"id": "100", "name": "@everyone", "position": 0, "color": 0, "permissions": "68608"},
                    {"id": "501", "name": "Low", "position": 1, "color": 255},
                    {"id": "502", "name": "High", "position": 3, "color": 16711680},
                    {"id": "503", "name": "Plain", "position": 5, "color": 0},
                ],
            }],
            "merged_members": [[{"user_id": "1", "roles": ["501"]}]],
        }),
    ));
    let mut sent = message("10", "111", &user("2", "friend"), "hey <@&501>");
    sent["guild_id"] = json!("100");
    sent["member"] = json!({"roles": ["501", "502", "503"], "nick": "Buddy"});
    sent["mention_roles"] = json!(["501"]);
    cache.apply(&event("MESSAGE_CREATE", &sent));
    let guild = GuildId::new(100);
    assert_eq!(cache.nickname(guild, UserId::new(2)), Some("Buddy"));
    assert_eq!(cache.role_color(guild, UserId::new(2)), Some(16_711_680));
    assert_eq!(cache.role_color(guild, UserId::new(1)), Some(255));
    assert_eq!(cache.mentions(ChannelId::new(111)), 1);

    cache.apply(&event(
        "GUILD_MEMBER_UPDATE",
        &json!({"guild_id": "100", "user": user("2", "friend"), "roles": [], "nick": null}),
    ));
    assert_eq!(cache.nickname(guild, UserId::new(2)), None);
    assert_eq!(cache.role_color(guild, UserId::new(2)), None);
}

#[test]
fn tracks_who_is_in_voice_channels() {
    let mut cache = ready_cache();
    let voice = |cache: &Cache| -> Vec<u64> {
        cache
            .voice_members(cache.channel(ChannelId::new(112)).unwrap())
            .into_iter()
            .map(|state| state.user_id.get())
            .collect()
    };
    cache.apply(&event(
        "VOICE_STATE_UPDATE",
        &json!({"guild_id": "100", "channel_id": "112", "user_id": "3", "self_mute": true}),
    ));
    cache.apply(&event(
        "VOICE_STATE_UPDATE",
        &json!({"guild_id": "100", "channel_id": "112", "user_id": "2"}),
    ));
    assert_eq!(voice(&cache), [2, 3]);
    let streaming = |on: bool| {
        event(
            "VOICE_STATE_UPDATE",
            &json!({"guild_id": "100", "channel_id": "112", "user_id": "3", "self_stream": on}),
        )
    };
    cache.apply(&streaming(true));
    assert_eq!(voice(&cache), [3, 2], "streams come first");
    cache.apply(&streaming(false));
    assert_eq!(voice(&cache), [2, 3]);
    cache.apply(&event(
        "VOICE_STATE_UPDATE",
        &json!({"guild_id": "100", "channel_id": null, "user_id": "3"}),
    ));
    assert_eq!(voice(&cache), [2]);
    cache.apply(&event("GUILD_DELETE", &json!({"id": "100"})));
    cache.apply(&event(
        "GUILD_CREATE",
        &json!({"id": "100", "name": "Guild", "channels": [{"id": "112", "type": 2, "name": "voice"}]}),
    ));
    assert!(voice(&cache).is_empty());
}

#[test]
fn an_older_window_stays_detached_until_reset() {
    let mut cache = ready_cache();
    let author = user("2", "friend");
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("900", "111", &author, "latest"),
    ));
    let old: Vec<Message> = ["100", "101", "102"]
        .iter()
        .map(|id| serde_json::from_value(message(id, "111", &author, "old")).unwrap())
        .collect();
    cache.show_around(ChannelId::new(111), old);
    let ids = |cache: &Cache| -> Vec<u64> {
        cache
            .messages(ChannelId::new(111))
            .map(|messages| {
                messages
                    .entries()
                    .iter()
                    .map(|entry| entry.message.id.get())
                    .collect()
            })
            .unwrap_or_default()
    };
    assert!(cache.messages(ChannelId::new(111)).unwrap().detached);
    assert_eq!(ids(&cache), [100, 101, 102]);
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("901", "111", &author, "newer"),
    ));
    assert_eq!(ids(&cache), [100, 101, 102]);
    assert_eq!(
        cache.channel(ChannelId::new(111)).unwrap().last_message_id,
        Some(MessageId::new(901))
    );
    cache.reset_messages(ChannelId::new(111));
    assert!(cache.messages(ChannelId::new(111)).is_none());
}

#[test]
fn reads_voice_states_from_ready_supplemental() {
    let mut cache = ready_cache();
    cache.apply(&event(
        "READY_SUPPLEMENTAL",
        &json!({
            "merged_presences": {"friends": [], "guilds": []},
            "guilds": [{"id": "100", "voice_states": [{"user_id": "2", "channel_id": "112"}]}],
        }),
    ));
    let voice = cache.voice_members(cache.channel(ChannelId::new(112)).unwrap());
    assert_eq!(voice.len(), 1);
}

#[test]
fn a_status_that_ran_out_counts_as_online() {
    let mut cache = Cache::default();
    let later = crate::session::now_ms() + 60_000;
    cache.set_saved_status(Status::Dnd, Some(later));
    assert_eq!(cache.saved_status(), Some(Status::Dnd));
    cache.set_saved_status(Status::Dnd, Some(1));
    assert_eq!(cache.saved_status(), Some(Status::Online));
    cache.set_saved_status(Status::Dnd, None);
    assert_eq!(cache.saved_status(), Some(Status::Dnd));
}

#[test]
fn a_partial_settings_update_can_clear_the_custom_status() {
    let start = UserSettings {
        custom_status: Some("busy".to_owned()),
        ..UserSettings::default()
    };
    let mut cache = Cache::default();
    cache.apply(&event(
        "READY",
        &json!({"user": user("1", "me"), "session_id": "s", "user_settings_proto": start.to_proto()}),
    ));
    assert_eq!(cache.custom_status(), Some("busy"));
    let status = [0x5a, 0x00];
    let cleared = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, status);
    cache.apply(&event(
        "USER_SETTINGS_PROTO_UPDATE",
        &json!({"settings": {"type": 1, "proto": cleared}, "partial": true}),
    ));
    assert_eq!(cache.custom_status(), None);

    let expired = UserSettings {
        custom_status: Some("lunch".to_owned()),
        custom_status_expires_ms: Some(1),
        ..UserSettings::default()
    };
    cache.apply(&event(
        "USER_SETTINGS_PROTO_UPDATE",
        &json!({"settings": {"type": 1, "proto": expired.to_proto()}, "partial": false}),
    ));
    assert_eq!(cache.custom_status(), None);
}

#[test]
fn guild_settings_updates_replace_channel_mutes() {
    let mut cache = ready_cache();
    let muted = |cache: &Cache, id: u64| cache.is_channel_muted(ChannelId::new(id));
    cache.apply(&event(
        "USER_GUILD_SETTINGS_UPDATE",
        &json!({"guild_id": "100", "muted": false, "channel_overrides": [
            {"channel_id": "111", "muted": true},
            {"channel_id": "113", "muted": true, "mute_config": {"end_time": "2000-01-01T00:00:00Z"}},
        ]}),
    ));
    assert!(muted(&cache, 111));
    assert!(!muted(&cache, 113));
    cache.apply(&event(
        "USER_GUILD_SETTINGS_UPDATE",
        &json!({"guild_id": "100", "muted": true, "mute_config": {"end_time": null}, "channel_overrides": []}),
    ));
    assert!(!muted(&cache, 111));
    assert!(cache.is_guild_muted(GuildId::new(100)));
}

#[test]
fn notification_levels_decide_alerts() {
    let mut cache = ready_cache();
    let plain: Message =
        serde_json::from_value(message("500", "111", &user("2", "friend"), "hello")).unwrap();
    let mut everyone: Message =
        serde_json::from_value(message("501", "111", &user("2", "friend"), "@everyone")).unwrap();
    everyone.mention_everyone = true;
    assert!(!cache.should_alert(&plain));
    assert!(cache.should_alert(&everyone));
    cache.apply(&event(
        "USER_GUILD_SETTINGS_UPDATE",
        &json!({"guild_id": "100", "message_notifications": 0, "channel_overrides": []}),
    ));
    assert!(cache.should_alert(&plain));
    cache.apply(&event(
        "USER_GUILD_SETTINGS_UPDATE",
        &json!({"guild_id": "100", "message_notifications": 1, "suppress_everyone": true, "channel_overrides": []}),
    ));
    assert!(!cache.should_alert(&everyone));
    cache.apply(&event(
        "USER_GUILD_SETTINGS_UPDATE",
        &json!({"guild_id": "100", "message_notifications": 0, "channel_overrides": [{"channel_id": "111", "message_notifications": 2}]}),
    ));
    assert!(!cache.should_alert(&plain));
    let dm: Message =
        serde_json::from_value(message("502", "200", &user("2", "friend"), "psst")).unwrap();
    assert!(cache.should_alert(&dm));
}

#[test]
fn passive_updates_refresh_servers_you_are_not_viewing() {
    let mut cache = ready_cache();
    let guild = GuildId::new(100);
    let voice = |cache: &Cache| -> Vec<u64> {
        cache
            .voice_members(cache.channel(ChannelId::new(112)).unwrap())
            .into_iter()
            .map(|state| state.user_id.get())
            .collect()
    };
    assert_eq!(cache.guild_activity(guild), (false, 0));
    cache.apply(&event(
        "PASSIVE_UPDATE_V2",
        &json!({
            "guild_id": "100",
            "updated_channels": [
                {"id": "111", "last_message_id": "80", "last_pin_timestamp": null},
                {"id": "999", "last_message_id": "80"},
                {"id": "113", "last_message_id": null},
            ],
            "updated_voice_states": [
                {"channel_id": "112", "user_id": "4", "session_id": "a"},
                {"channel_id": "112", "user_id": "3", "session_id": "b"},
            ],
            "removed_voice_states": [],
            "updated_members": [{"user": user("4", "newcomer"), "nick": "Newbie", "roles": []}],
        }),
    ));
    assert_eq!(cache.guild_activity(guild), (true, 0));
    assert!(cache.is_unread(cache.channel(ChannelId::new(111)).unwrap()));
    assert!(!cache.is_unread(cache.channel(ChannelId::new(113)).unwrap()));
    assert_eq!(voice(&cache), [4, 3]);
    assert_eq!(cache.nickname(guild, UserId::new(4)), Some("Newbie"));

    assert_eq!(
        cache.mark_read(ChannelId::new(111)),
        Some(MessageId::new(80))
    );
    cache.apply(&event(
        "PASSIVE_UPDATE_V2",
        &json!({
            "guild_id": "100",
            "updated_channels": [{"id": "111", "last_message_id": "70"}],
            "updated_voice_states": [],
            "removed_voice_states": ["4"],
            "updated_members": [],
        }),
    ));
    assert_eq!(cache.guild_activity(guild), (false, 0));
    assert_eq!(voice(&cache), [3]);
}

#[test]
fn batched_reactions_count_every_user() {
    let mut cache = ready_cache();
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("80", "111", &user("2", "friend"), "a"),
    ));
    cache.apply(&event(
        "MESSAGE_REACTION_ADD",
        &json!({"channel_id": "111", "message_id": "80", "user_id": "2", "emoji": {"id": null, "name": "🎉"}}),
    ));
    cache.apply(&event(
        "MESSAGE_REACTION_ADD_MANY",
        &json!({
            "channel_id": "111",
            "message_id": "80",
            "reactions": [
                {"users": ["3", "4"], "emoji": {"id": null, "name": "🎉"}},
                {"users": ["1"], "emoji": {"id": "7", "name": "blob"}},
            ],
        }),
    ));
    let messages = cache.messages(ChannelId::new(111)).unwrap();
    let reactions: Vec<(Option<&str>, u32, bool)> = messages.entries()[0]
        .message
        .reactions
        .iter()
        .map(|reaction| (reaction.emoji.name.as_deref(), reaction.count, reaction.me))
        .collect();
    assert_eq!(reactions, [(Some("🎉"), 3, false), (Some("blob"), 1, true)]);
}

fn text_channel(overwrites: &Value) -> Value {
    json!({"id": "111", "type": 0, "guild_id": "100", "name": "general", "permission_overwrites": overwrites})
}

fn everyone(allow: u64, deny: u64) -> Value {
    json!([{"id": "100", "type": 0, "allow": allow.to_string(), "deny": deny.to_string()}])
}

fn as_a_plain_member(cache: &mut Cache, permissions: Permissions) {
    cache.apply(&event(
        "GUILD_CREATE",
        &json!({
            "id": "100", "name": "guild", "owner_id": "2",
            "roles": [{"id": "100", "name": "@everyone", "permissions": permissions.0.to_string()}],
            "members": [{"user": user("1", "me"), "roles": []}],
            "channels": [text_channel(&json!([]))],
        }),
    ));
}

#[test]
fn threads_follow_the_rules_of_their_channel() {
    let mut cache = ready_cache();
    as_a_plain_member(
        &mut cache,
        Permissions(1 << 10 | 1 << 11 | 1 << 35 | 1 << 38),
    );
    cache.apply(&event("THREAD_CREATE", &thread("120", "notes")));
    let channel = |cache: &Cache, id| cache.channel(ChannelId::new(id)).unwrap().clone();
    assert!(cache.can_start_thread(&channel(&cache, 111)));
    assert!(!cache.can_start_thread(&channel(&cache, 120)));
    assert!(cache.can_send(&channel(&cache, 120)));

    cache.apply(&event(
        "CHANNEL_UPDATE",
        &text_channel(&everyone(0, 1 << 35 | 1 << 38)),
    ));
    assert!(!cache.can_start_thread(&channel(&cache, 111)));
    assert!(cache.can_send(&channel(&cache, 111)));
    assert!(!cache.can_send(&channel(&cache, 120)));

    cache.apply(&event(
        "CHANNEL_UPDATE",
        &text_channel(&everyone(0, 1 << 11)),
    ));
    assert!(!cache.can_send(&channel(&cache, 111)));
    assert!(cache.can_send(&channel(&cache, 120)));

    let mut locked = thread("120", "notes");
    locked["thread_metadata"] = json!({"archived": false, "locked": true});
    cache.apply(&event("THREAD_UPDATE", &locked));
    assert!(!cache.can_send(&channel(&cache, 120)));
}

#[test]
fn a_message_knows_its_thread_and_counts_replies() {
    let mut cache = ready_cache();
    let mut starter = message("130", "111", &user("2", "sam"), "it crashes");
    let mut started = thread("130", "it crashes");
    started["message_count"] = json!(4);
    started["last_message_id"] = json!("140");
    starter["thread"] = started;
    let starter: Message = serde_json::from_value(starter).unwrap();
    cache.merge_history(ChannelId::new(111), vec![starter.clone()], true);
    let replies = |cache: &Cache| cache.thread_on(&starter).unwrap().message_count;
    assert_eq!(replies(&cache), Some(4));

    let reply = event(
        "MESSAGE_CREATE",
        &message("141", "130", &user("2", "sam"), "again"),
    );
    cache.apply(&reply);
    cache.apply(&reply);
    assert_eq!(replies(&cache), Some(5));

    let other = message("131", "111", &user("2", "sam"), "no thread here");
    assert!(
        cache
            .thread_on(&serde_json::from_value(other).unwrap())
            .is_none()
    );
}

#[test]
fn a_thread_remembers_its_latest_reply() {
    let mut cache = ready_cache();
    let reply = |id: &str, text: &str| message(id, "120", &user("2", "sam"), text);
    let latest = |cache: &Cache| {
        cache
            .latest_reply(ChannelId::new(120))
            .map(|reply| reply.content.clone())
    };
    let mut started = thread("120", "notes");
    started["message_count"] = json!(1);
    started["last_message_id"] = json!("130");
    started["most_recent_message"] = reply("130", "from the server list");
    cache.apply(&event("THREAD_CREATE", &started));
    assert_eq!(latest(&cache).as_deref(), Some("from the server list"));

    cache.apply(&event(
        "THREAD_LIST_SYNC",
        &json!({"guild_id": "100", "threads": [thread("120", "notes")],
            "most_recent_messages": [reply("131", "from a sync")]}),
    ));
    assert_eq!(latest(&cache).as_deref(), Some("from a sync"));

    cache.apply(&event("MESSAGE_CREATE", &reply("132", "live")));
    cache.apply(&event(
        "MESSAGE_UPDATE",
        &json!({"id": "132", "channel_id": "120", "content": "live, edited"}),
    ));
    assert_eq!(latest(&cache).as_deref(), Some("live, edited"));

    cache.apply(&event(
        "MESSAGE_DELETE",
        &json!({"id": "132", "channel_id": "120"}),
    ));
    assert_eq!(latest(&cache), None);

    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("133", "111", &user("2", "sam"), "not a thread"),
    ));
    assert!(cache.latest_reply(ChannelId::new(111)).is_none());
}

#[test]
fn super_reactions_are_counted_and_never_taken_for_normal_ones() {
    let mut cache = ready_cache();
    let mut sent = message("80", "111", &user("2", "friend"), "a");
    sent["reactions"] = json!([{
        "emoji": {"id": null, "name": "🎉"}, "count": 3, "me": false, "me_burst": false,
        "count_details": {"burst": 1, "normal": 2},
    }]);
    cache.apply(&event("MESSAGE_CREATE", &sent));
    let mine = json!({"channel_id": "111", "message_id": "80", "user_id": "1", "type": 1,
        "emoji": {"id": null, "name": "🎉"}});
    let counts = |cache: &Cache| {
        let messages = cache.messages(ChannelId::new(111)).unwrap();
        let reaction = &messages.entries()[0].message.reactions[0];
        let supers = reaction.count_details.burst;
        (reaction.count, supers, reaction.me, reaction.me_burst)
    };
    cache.apply(&event("MESSAGE_REACTION_ADD", &mine));
    assert_eq!(counts(&cache), (4, 2, false, true));
    cache.apply(&event("MESSAGE_REACTION_REMOVE", &mine));
    assert_eq!(counts(&cache), (3, 1, false, false));
}

#[test]
fn only_threads_you_joined_and_that_are_active_are_listed() {
    let mut cache = ready_cache();
    let day = 86_400_000_u64;
    let started = 1_800_000_000_000_u64;
    let at = |ms: u64, last: u64| (((ms - 1_420_070_400_000) << 22) + last).to_string();
    let mut mine = thread(&at(started, 1), "mine");
    mine["member"] = json!({"user_id": "1"});
    mine["thread_metadata"] = json!({"archived": false, "auto_archive_duration": 1440});
    let recent = message(
        &at(started + day, 2),
        &at(started, 1),
        &user("2", "friend"),
        "reply",
    );
    let theirs = thread(&at(started, 3), "theirs");
    cache.apply(&event(
        "THREAD_LIST_SYNC",
        &json!({"guild_id": "100", "threads": [mine, theirs], "most_recent_messages": [recent]}),
    ));
    let listed = |now: u64| -> Vec<&str> {
        cache
            .channels
            .values()
            .filter(|channel| channel.kind.is_thread() && cache.is_listed(channel, now))
            .filter_map(|channel| channel.name.as_deref())
            .collect()
    };
    assert_eq!(listed(started + day + day / 2), ["mine"]);
    assert!(listed(started + 2 * day + 1).is_empty());
}
