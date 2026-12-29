use discidium_model::FavoriteGif;
use serde_json::{Value, json};

use super::*;
use crate::cache::tests::{event, message, user};

const ME: UserId = UserId::new(1);
const FRIEND: UserId = UserId::new(2);
const GUILD: GuildId = GuildId::new(100);
const CHANNEL: ChannelId = ChannelId::new(111);
const THREAD: ChannelId = ChannelId::new(120);

fn guild() -> Value {
    json!({
        "id": GUILD, "name": "Studio",
        "members": [{"user_id": ME, "roles": []}],
        "roles": [{"id": GUILD, "permissions": "66560"}],
        "channels": [{"id": CHANNEL, "type": 0}],
        "threads": [{"id": THREAD, "parent_id": CHANNEL, "type": 11, "last_message_id": "130"}]
    })
}

fn ready(guild: Value) -> Event {
    event(
        "READY",
        &json!({
            "session_id": "s", "user": user("1", "me"), "guilds": [guild]
        }),
    )
}

fn restart(cache: &Cache) -> Cache {
    let bytes = cache.offline_snapshot().unwrap().encode().unwrap();
    Cache::from_offline(&bytes, ME).unwrap()
}

fn populated() -> Cache {
    let mut cache = Cache::default();
    cache.apply(&ready(guild()));
    cache.set_note(FRIEND, "studio partner".into());
    cache.set_favorite_gifs(
        FavoriteGifs::default()
            .with(FavoriteGif {
                url: "https://example.com/art".into(),
                src: "https://example.com/art.webp".into(),
                video: false,
                width: 320,
                height: 240,
            })
            .unwrap(),
    );
    let reply = message("130", "120", &user("2", "friend"), "old");
    cache.apply(&event("MESSAGE_CREATE", &reply));
    cache.watch_member_channel(GUILD, CHANNEL);
    cache.apply(&event(
        "GUILD_MEMBER_LIST_UPDATE",
        &json!({
            "guild_id": GUILD, "id": "restricted", "member_count": 3, "online_count": 1,
            "ops": [{"op":"SYNC","range":[2,2],"items":[{"member":{
                "user":user("2","friend"), "nick":"Bee", "roles":[]
            }}]}]
        }),
    ));
    cache
}

#[test]
fn a_second_offline_restart_keeps_metadata_not_yet_refreshed() {
    let original = populated();
    let mut online = restart(&original);
    online.apply(&ready(guild()));
    let asked = Instant::now();
    assert!(online.ask_note(FRIEND, asked));
    assert!(online.ask_latest_reply(THREAD, asked));
    let mut saved = restart(&online);
    assert_eq!(saved.note(FRIEND), Some("studio partner"));
    assert_eq!(saved.favorite_gifs(), original.favorite_gifs());
    assert_eq!(saved.member_rows(GUILD), original.member_rows(GUILD));
    assert_eq!(saved.member_counts(GUILD), original.member_counts(GUILD));
    assert_eq!(saved.latest_reply(THREAD), original.latest_reply(THREAD));

    saved.apply(&ready(guild()));
    assert!(!saved.emoji_uses_loaded());
    assert!(saved.ask_note(FRIEND, asked));
    assert!(saved.ask_latest_reply(THREAD, asked));
    saved.finish_note(FRIEND, asked, None);
    saved.finish_latest_reply(THREAD, asked, None);
    assert_eq!(saved.note(FRIEND), Some("studio partner"));
    assert!(saved.latest_reply(THREAD).is_some());
    assert!(saved.ask_note(FRIEND, asked));
    assert!(saved.ask_latest_reply(THREAD, asked));
    saved.apply(&event(
        "USER_NOTE_UPDATE",
        &json!({"id": FRIEND, "note": "new"}),
    ));
    saved.finish_note(FRIEND, asked, Some("late".into()));
    assert_eq!(saved.note(FRIEND), Some("new"));
    assert!(!saved.ask_note(FRIEND, asked));
    saved.finish_latest_reply(THREAD, asked, Some(&[]));
    assert!(saved.latest_reply(THREAD).is_none());
}

#[test]
fn authoritative_updates_supersede_stale_metadata() {
    let mut cache = populated();
    cache.apply(&ready(guild()));
    cache.apply(&event(
        "THREAD_LIST_SYNC",
        &json!({
            "guild_id": GUILD, "threads": guild()["threads"],
            "most_recent_messages": [message("130", "120", &user("2", "friend"), "edited")]
        }),
    ));
    assert_eq!(cache.latest_reply(THREAD).unwrap().content, "edited");
    assert!(!cache.ask_latest_reply(THREAD, Instant::now()));
    cache.apply(&event(
        "GUILD_MEMBER_LIST_UPDATE",
        &json!({
            "guild_id": GUILD, "id": "restricted",
            "ops": [{"op":"SYNC", "range":[0,99], "items":[{"member":{"user": user("3","new")}}]}]
        }),
    ));
    assert_eq!(cache.member_rows(GUILD).len(), 1);
    cache.apply(&event(
        "USER_SETTINGS_PROTO_UPDATE",
        &json!({
            "settings": {"type": 2, "proto": ""}, "partial": false
        }),
    ));
    cache.apply(&event(
        "USER_NOTE_UPDATE",
        &json!({"id": FRIEND, "note": ""}),
    ));
    cache.apply(&event(
        "THREAD_DELETE",
        &json!({"id": THREAD, "guild_id": GUILD, "type": 11}),
    ));
    let saved = restart(&cache);
    assert_eq!(saved.favorite_gifs(), Some(&FavoriteGifs::default()));
    assert_eq!(saved.note(FRIEND), Some(""));
    assert!(saved.latest_reply(THREAD).is_none());
}

#[test]
fn ready_rechecks_channel_access_and_never_shares_metadata_between_accounts() {
    let mut cache = populated();
    let mut denied = guild();
    denied["roles"][0]["permissions"] = json!("0");
    cache.apply(&ready(denied));
    assert!(cache.latest_reply(THREAD).is_none());
    assert!(cache.member_rows(GUILD).is_empty());

    let mut cache = populated();
    cache.apply(&event(
        "READY",
        &json!({
            "session_id":"s", "user":user("3", "other"), "guilds":[guild()]
        }),
    ));
    assert!(cache.note(FRIEND).is_none());
    assert!(cache.favorite_gifs().is_none());
    assert!(cache.latest_reply(THREAD).is_none());
    assert!(cache.member_rows(GUILD).is_empty());
}

#[test]
fn unavailable_guild_metadata_waits_for_create_and_respects_deletes() {
    let mut cache = populated();
    let unavailable = ready(json!({"id": GUILD, "unavailable": true}));
    cache.apply(&unavailable);
    assert!(cache.member_rows(GUILD).is_empty());
    assert!(cache.latest_reply(THREAD).is_none());
    let mut saved = restart(&cache);
    saved.apply(&unavailable);
    saved.apply(&event("GUILD_CREATE", &guild()));
    assert_eq!(saved.latest_reply(THREAD).unwrap().content, "old");
    assert_eq!(saved.member_rows(GUILD).len(), 3);

    cache.apply(&event(
        "MESSAGE_DELETE",
        &json!({"channel_id": THREAD, "id": "130"}),
    ));
    cache.apply(&event("GUILD_CREATE", &guild()));
    assert!(cache.latest_reply(THREAD).is_none());
    cache.apply(&event(
        "CHANNEL_DELETE",
        &json!({"id": CHANNEL, "guild_id": GUILD, "type": 0}),
    ));
    assert!(cache.member_rows(GUILD).is_empty());
}
