use discidium_model::GuildFolder;
use serde_json::json;

use super::super::tests::{event, message, ready_cache, user};
use super::*;

const ME: UserId = UserId::new(1);
const FRIEND: UserId = UserId::new(2);
const DM: ChannelId = ChannelId::new(200);
const GROUP: ChannelId = ChannelId::new(201);

fn restore(cache: &Cache) -> Cache {
    let bytes = cache.offline_snapshot().unwrap().encode().unwrap();
    Cache::from_offline(&bytes, ME).unwrap()
}

fn row(id: u64, channel: ChannelId, text: &str) -> Message {
    serde_json::from_value(message(
        &id.to_string(),
        &channel.to_string(),
        &user("2", "friend"),
        text,
    ))
    .unwrap()
}

#[test]
fn only_restores_a_complete_snapshot_for_this_account_and_format() {
    assert!(Cache::default().offline_snapshot().is_none());
    let mut snapshot = ready_cache().offline_snapshot().unwrap();
    let bytes = snapshot.encode().unwrap();
    assert!(Cache::from_offline(&bytes, FRIEND).is_none());
    assert!(Cache::from_offline(&bytes[..bytes.len() / 2], ME).is_none());
    snapshot.format += 1;
    assert!(Cache::from_offline(&snapshot.encode().unwrap(), ME).is_none());
}

#[test]
fn restores_stream_boost_and_defaults_older_snapshots_to_zero() {
    let mut cache = ready_cache();
    let voice = ChannelId::new(41);
    cache.apply(&event(
        "GUILD_CREATE",
        &json!({
            "id": "40", "premium_tier": 2,
            "channels": [{"id": voice, "type": 2}]
        }),
    ));
    assert_eq!(cache.stream_boost(voice), 2);
    assert_eq!(restore(&cache).stream_boost(voice), 2);

    let mut saved = serde_json::to_value(cache.offline_snapshot().unwrap()).unwrap();
    saved["guilds"]["40"]
        .as_object_mut()
        .unwrap()
        .remove("premium_tier");
    let old = Cache::from_offline(&serde_json::to_vec(&saved).unwrap(), ME).unwrap();
    assert!(old.channel(voice).is_some());
    assert_eq!(old.stream_boost(voice), 0);
}

#[test]
fn private_account_contacts_are_not_in_the_saved_history() {
    let mut cache = Cache::default();
    cache.apply(&event("READY", &json!({
        "session_id": "session",
        "user": {"id": ME, "username": "me", "email":"contact@example.invalid", "phone":"private-number"}
    })));
    assert!(cache.me().unwrap().email.is_some());
    assert!(cache.user(ME).unwrap().phone.is_some());
    let snapshot = cache.offline_snapshot().unwrap().encode().unwrap();
    let text = std::str::from_utf8(&snapshot).unwrap();
    assert!(!text.contains("contact@example.invalid"));
    assert!(!text.contains("private-number"));
    assert!(Cache::from_offline(&snapshot, ME).is_some());
}

#[test]
fn restores_the_rail_member_list_permissions_threads_and_direct_messages() {
    let mut cache = ready_cache();
    let guild = GuildId::new(40);
    let general = ChannelId::new(41);
    let thread = ChannelId::new(42);
    cache.apply(&event("GUILD_CREATE", &json!({
        "id": guild, "name": "Garden",
        "roles": [
            {"id": guild, "permissions": "66560"},
            {"id": "44", "color": 77, "name": "helpers", "permissions": "2048"}
        ],
        "members": [{"user_id": ME, "roles": ["44"]}],
        "channels": [{"id": general, "name": "general", "type": 0,
            "permission_overwrites": [{"id": "44", "type": 0, "deny": "2048"}]}],
        "threads": [{"id": thread, "name": "plans", "parent_id": general, "type": 11, "member": {}}]
    })));
    cache.apply(&event(
        "GUILD_MEMBER_LIST_UPDATE",
        &json!({
            "guild_id": guild, "id": "everyone", "online_count": 1, "member_count": 3,
            "ops": [{"op":"SYNC","range":[2,2],"items":[{"member":{
                "user":user("2","friend"), "nick":"Bee", "roles":["44"]
            }}]}]
        }),
    ));
    cache.set_settings(UserSettings {
        folders: Some(vec![GuildFolder {
            id: Some(12),
            guilds: vec![guild],
            name: Some("Projects".into()),
            color: None,
        }]),
        custom_status: Some("planting".into()),
        allows_recording: Some(false),
        ..UserSettings::default()
    });
    cache.set_favorite_gifs(FavoriteGifs::default());
    cache.set_channel_muted(general, true);
    cache.set_guild_alerts(guild, ALERT_NOTHING);
    cache.set_collapsed(ChannelId::new(110), true);
    cache.apply(&event(
        "RELATIONSHIP_ADD",
        &json!({"id": FRIEND, "type": 1}),
    ));
    cache.confirm_sent(row(10, DM, "hi"));
    cache.confirm_sent(row(11, thread, "reply"));
    cache.set_pins(thread, vec![row(11, thread, "reply")]);

    let saved = restore(&cache);
    assert_eq!(
        saved.guilds().map(|g| g.id).collect::<Vec<_>>(),
        [GuildId::new(100), guild]
    );
    assert_eq!(saved.settings(), cache.settings());
    assert_eq!(saved.favorite_gifs(), cache.favorite_gifs());
    assert_eq!(saved.guild(guild), cache.guild(guild));
    assert!(
        saved
            .guild_permissions(guild)
            .contains(Permissions::SEND_MESSAGES)
    );
    assert!(!saved.can_send(saved.channel(general).unwrap()));
    assert_eq!(saved.nickname(guild, FRIEND), Some("Bee"));
    assert_eq!(saved.role_color(guild, FRIEND), Some(77));
    assert_eq!(saved.member_rows(guild), cache.member_rows(guild));
    assert_eq!(saved.member_counts(guild).unwrap().total, 3);
    assert!(saved.is_joined(thread));
    assert!(saved.is_channel_muted(general));
    assert_eq!(saved.guild_alerts(guild), ALERT_NOTHING);
    assert!(saved.is_collapsed(ChannelId::new(110)));
    assert_eq!(saved.pins(thread), cache.pins(thread));
    assert_eq!(saved.latest_reply(thread), cache.latest_reply(thread));
    assert_eq!(saved.relationship(FRIEND), Some(RelationshipKind::Friend));
    assert_eq!(saved.direct_channel(FRIEND), Some(DM));
    assert_eq!(
        saved.channel_label(saved.channel(GROUP).unwrap()),
        "friend, other"
    );
    assert_eq!(saved.mentions(DM), 1);
    assert_eq!(saved.unread_since(DM), Some(MessageId::new(5)));
}

#[test]
fn snapshots_keep_all_pages_and_previews_while_live_history_changes() {
    let mut cache = ready_cache();
    cache.merge_history(DM, (51..=100).map(|id| row(id, DM, "old")).collect(), false);
    cache.merge_history(DM, (1..=50).map(|id| row(id, DM, "older")).collect(), true);
    let preview = vec![row(120, GROUP, "preview")];
    cache.begin_preview(GROUP);
    cache.remember_preview(GROUP, &preview);
    cache.merge_history(GROUP, preview, true);
    let snapshot = cache.offline_snapshot().unwrap();
    cache.remove_message(DM, MessageId::new(51));
    cache.confirm_sent(row(101, DM, "later"));
    let mut saved = Cache::from_offline(&snapshot.encode().unwrap(), ME).unwrap();
    assert_eq!(
        saved.messages(GROUP).unwrap().entries()[0].message.content,
        "preview"
    );
    assert!(saved.take_preview(GROUP));
    let history = saved.messages(DM).unwrap();
    assert_eq!(history.entries().len(), 100);
    assert!(history.get(MessageId::new(51)).is_some());
    assert!(history.get(MessageId::new(101)).is_none());
    assert!(history.reached_start && history.needs_refresh() && !history.history_loaded);
    assert!(!saved.can_ack_visible(DM));

    saved.merge_history(
        DM,
        (51..=100).map(|id| row(id, DM, "edited")).collect(),
        false,
    );
    let history = saved.messages(DM).unwrap();
    assert!(history.reached_start && history.history_loaded && !history.needs_refresh());
    assert_eq!(history.oldest_sent(), Some(MessageId::new(1)));
    assert_eq!(
        history.get(MessageId::new(51)).unwrap().message.content,
        "edited"
    );
}

#[test]
fn restarting_twice_does_not_treat_live_arrivals_as_a_continuous_page() {
    let mut cache = ready_cache();
    cache.merge_history(DM, vec![row(10, DM, "old")], true);
    let mut stale = restore(&cache);
    stale.confirm_sent(row(30, DM, "live"));
    let mut saved = restore(&stale);
    assert_eq!(saved.messages(DM).unwrap().entries().len(), 2);
    saved.merge_history(DM, vec![row(30, DM, "latest")], false);
    let history = saved.messages(DM).unwrap();
    assert_eq!(history.oldest_sent(), Some(MessageId::new(30)));
    assert!(!history.reached_start);
}

#[test]
fn excludes_voice_typing_pending_failed_and_ephemeral_messages() {
    let mut cache = ready_cache();
    cache.apply(&event(
        "VOICE_STATE_UPDATE",
        &json!({
            "user_id": FRIEND, "guild_id": "100", "channel_id": "112", "session_id": "voice-secret"
        }),
    ));
    cache.apply(&event(
        "CALL_CREATE",
        &json!({
            "channel_id": DM, "message_id":"12", "ringing":[ME], "region":"x",
            "voice_states":[{"user_id": FRIEND, "channel_id": DM, "session_id":"call-secret"}]
        }),
    ));
    let mut sent = message("13", "200", &user("2", "friend"), "sent");
    sent["webhook_token"] = json!("webhook-secret");
    sent["interaction"] = json!({"name":"help","user":user("1","me"),"token":"interaction-secret"});
    cache.apply(&event("MESSAGE_CREATE", &sent));
    let mut temporary = row(14, DM, "ephemeral");
    temporary.flags = 1 << 6;
    cache.confirm_sent(temporary);
    for (id, channel) in [(15, DM), (16, DM), (17, GROUP)] {
        cache.keep_unsent(
            MessageId::new(id),
            Unsent {
                message: Outgoing::new(channel, "draft-secret".into()),
                error: None,
            },
        );
    }
    cache.fail_unsent(MessageId::new(16), "failed".into());
    cache.apply(&event(
        "TYPING_START",
        &json!({"channel_id":DM,"user_id":FRIEND,"timestamp":1}),
    ));
    let bytes = cache.offline_snapshot().unwrap().encode().unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(
        !text.contains("secret") && !text.contains("ephemeral") && !text.contains("session_id")
    );
    let parked = Cache::from_snapshot(cache.offline_snapshot().unwrap(), ME).unwrap();
    assert!(parked.messages(GROUP).is_none());
    assert_eq!(parked.messages(DM).unwrap().entries().len(), 1);
    assert!(parked.call(DM).is_none() && parked.voice.is_empty() && parked.typing.is_empty());
    let saved = Cache::from_offline(&bytes, ME).unwrap();
    assert!(saved.call(DM).is_none() && saved.voice.is_empty() && saved.typing.is_empty());
    assert_eq!(saved.unsent().count(), 0);
    assert!(saved.messages(GROUP).is_none());
    assert_eq!(saved.messages(DM).unwrap().entries().len(), 1);
}
