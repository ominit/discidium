use std::hint::black_box;

use baseline_perf::section;
use discidium_core::Cache;
use discidium_core::model::gateway::{Event, Payload};
use discidium_core::model::{ChannelId, GuildId, ListItem, Message, MessageId, UserId};
use serde_json::{Value, json};

fn dispatch(cache: &mut Cache, frame: &str) -> Result<(), Box<dyn std::error::Error>> {
    let payload = Payload::parse(frame)?;
    let name = payload.t.as_deref().ok_or("missing event name")?;
    let data = payload.d.as_deref().ok_or("missing event data")?;
    cache.apply(&Event::parse(name, data)?);
    Ok(())
}

fn ready(data: Value) -> String {
    ready_for(data, 1)
}

fn ready_for(mut data: Value, user: u64) -> String {
    if let Value::Object(fields) = &mut data {
        fields.insert("session_id".into(), json!("demo"));
        fields.insert(
            "user".into(),
            json!({"id": user.to_string(), "username": "me"}),
        );
    }
    json!({"op": 0, "s": 1, "t": "READY", "d": data}).to_string()
}

#[test]
fn load_100_servers() {
    load_account(100);
}

#[test]
fn load_200_servers() {
    load_account(200);
}

fn account_frame(servers: u16, account: u64) -> String {
    let mut guilds = Vec::new();
    let mut members = Vec::new();
    let mut reads = Vec::new();
    let mut settings = Vec::new();
    for id in 100..100 + u64::from(servers) {
        let mut channels = Vec::new();
        for i in 0..50 {
            let channel = (id * 100 + i).to_string();
            channels.push(json!({
                "id": channel, "type": 0, "position": i, "name": format!("topic-{i}"),
                "last_message_id": (40000 + i).to_string()
            }));
            reads.push(json!({"id": channel, "last_message_id": "40000", "mention_count": u32::from(i % 20 == 1)}));
        }
        guilds.push(json!({
            "id": id.to_string(), "properties": {"name": format!("Server {id}")},
            "channels": channels, "roles": [{"id": id.to_string(), "permissions": "1024"}]
        }));
        members.push(json!([{"user_id": account.to_string(), "roles": []}]));
        settings.push(json!({"guild_id": id.to_string(), "muted": id % 4 == 0}));
    }
    let mut users = Vec::new();
    let mut dms = Vec::new();
    for i in 0..300 {
        let user = (1000 + i).to_string();
        users.push(json!({"id": user, "username": format!("friend{i}")}));
        dms.push(json!({
            "id": (30000 + i).to_string(), "type": 1, "last_message_id": (31000 + i).to_string(),
            "recipient_ids": [user]
        }));
    }
    ready_for(
        json!({
            "guilds": guilds, "merged_members": members, "users": users, "private_channels": dms,
            "read_state": {"entries": reads}, "user_guild_settings": {"entries": settings}
        }),
        account,
    )
}

fn load_account(servers: u16) {
    let frame = account_frame(servers, 1);
    let mut cache = Cache::default();
    let (rail, conversations) = section(|| {
        let result = dispatch(&mut cache, &frame);
        assert!(result.is_ok(), "invalid READY: {result:?}");
        let labels: Vec<_> = cache
            .private_channels()
            .iter()
            .map(|dm| cache.channel_label(dm))
            .collect();
        (cache.rail(), labels)
    });
    assert_eq!(rail.len(), usize::from(servers));
    for guild in cache.guilds() {
        assert_eq!(cache.channel_entries(guild.id).len(), 50);
    }
    let last = GuildId::new(99 + u64::from(servers));
    assert_eq!(cache.guild_activity(last), (true, 3));
    assert!(
        cache
            .channel(ChannelId::new(10001))
            .is_some_and(|c| cache.is_muted(c))
    );
    assert_eq!(conversations.len(), 300);
    assert_eq!(conversations.first().map(String::as_str), Some("friend299"));
}

fn populated_account() -> Result<Cache, Box<dyn std::error::Error>> {
    populated_for(1, 1)
}

fn populated_for(user: u64, per_guild: u64) -> Result<Cache, Box<dyn std::error::Error>> {
    let mut cache = Cache::default();
    dispatch(&mut cache, &account_frame(100, user))?;
    fill_history(&mut cache, user, 0..per_guild)?;
    Ok(cache)
}

fn fill_history(
    cache: &mut Cache,
    user: u64,
    offsets: std::ops::Range<u64>,
) -> Result<(), serde_json::Error> {
    for number in
        (100..200).flat_map(|guild| offsets.clone().map(move |offset| guild * 100 + offset))
    {
        let channel = ChannelId::new(number);
        let mut page = Vec::with_capacity(50);
        for i in 0..50 {
            let mut row: Message =
                serde_json::from_value(message(user * 10_000_000 + number * 100 + i))?;
            row.channel_id = channel;
            page.push(row);
        }
        cache.merge_history(channel, page, false);
    }
    Ok(())
}

#[test]
fn retain_three_hundred_channels() {
    let mut cache = populated_for(1, 0).unwrap();
    section(|| fill_history(&mut cache, 1, 0..3).unwrap());
    for guild in 100..200 {
        for offset in 0..3 {
            let channel = ChannelId::new(guild * 100 + offset);
            let history = cache.messages(channel).unwrap();
            assert_eq!(history.entries().len(), 50);
            assert!(
                history
                    .entries()
                    .iter()
                    .all(|row| row.message.channel_id == channel)
            );
        }
        assert!(cache.messages(ChannelId::new(guild * 100 + 3)).is_none());
    }
}

#[test]
fn switch_warm_account_caches() {
    let mut current = populated_account().unwrap();
    let mut parked = populated_for(2, 1).unwrap().offline_snapshot().unwrap();
    let channel = ChannelId::new(10000);
    section(|| {
        for next in [2, 1, 2, 1] {
            let old = current.offline_snapshot().unwrap();
            current = Cache::from_snapshot(parked, UserId::new(next)).unwrap();
            parked = old;
            assert_eq!(current.rail().len(), 100);
            assert_eq!(current.private_channels().len(), 300);
            let history = current.messages(channel).unwrap();
            assert_eq!(history.entries().len(), 50);
            assert_eq!(
                history.entries()[0].message.id.get(),
                next * 10_000_000 + 1_000_000
            );
        }
    });
    assert_eq!(current.me().unwrap().id, UserId::new(1));
}

#[test]
fn restore_offline_account() {
    let cache = populated_account().unwrap();
    let bytes = cache.offline_snapshot().unwrap().encode().unwrap();
    drop(cache);
    let restored = section(|| Cache::from_offline(&bytes, UserId::new(1)).unwrap());
    assert_eq!(restored.rail().len(), 100);
    assert_eq!(restored.private_channels().len(), 300);
    for guild in 100..200 {
        let messages = restored.messages(ChannelId::new(guild * 100)).unwrap();
        assert!(messages.needs_refresh());
        assert_eq!(messages.entries().len(), 50);
        assert!(restored.messages(ChannelId::new(guild * 100 + 1)).is_none());
    }
}

#[test]
fn typing_and_presence_with_saved_history() {
    let mut cache = populated_account().unwrap();
    let events = (1000..1300).flat_map(|user| {
        let user = user.to_string();
        [
            json!({"op":0, "t":"PRESENCE_UPDATE", "d":{"user":{"id":user}, "status":"online"}}).to_string(),
            json!({"op":0, "t":"TYPING_START", "d":{"channel_id":"10000", "user_id":user, "timestamp":1}}).to_string(),
        ]
    }).collect::<Vec<_>>();
    let before = std::time::Instant::now();
    let initial = cache.version();
    let saved = cache.offline_revision();
    section(|| {
        for batch in events.chunks(100) {
            for frame in batch {
                dispatch(&mut cache, frame).unwrap();
            }
            assert_eq!(cache.offline_revision(), saved);
        }
    });
    assert_eq!(cache.version() - initial, 600);
    assert!(cache.presence(UserId::new(1299)).is_some());
    assert_eq!(cache.typing(ChannelId::new(10000), before).len(), 300);
}

#[test]
fn rebuild_channel_list() {
    let mut channels = Vec::new();
    let mut threads = Vec::new();
    for group in 0..20 {
        let category = 1000 + group * 100;
        channels.push(json!({"id": category.to_string(), "type": 4, "name": format!("Group {group}"), "position": group}));
        for i in (1..=15).rev() {
            let id = category + i;
            channels.push(json!({
                "id": id.to_string(), "name": format!("topic-{id}"), "parent_id": category.to_string(),
                "type": if i == 15 { 2 } else { 0 }, "position": i,
                "permission_overwrites": [{"type": 0, "id": "100", "allow": "0",
                    "deny": if i == 14 { "1024" } else { "0" }}]
            }));
            if i <= 5 {
                threads.push(json!({
                    "id": (id + 50).to_string(), "type": 11, "name": format!("Discussion {id}"),
                    "parent_id": id.to_string(), "member": {"user_id": "1"}
                }));
            }
        }
    }
    let guild = json!({
        "id": "100", "name": "Workshop", "channels": channels, "threads": threads,
        "members": [{"user_id": "1", "roles": []}],
        "roles": [{"id": "100", "name": "@everyone", "permissions": "1024"}]
    });
    let mut cache = Cache::default();
    dispatch(&mut cache, &ready(json!({"guilds": [guild]}))).unwrap();

    let server = GuildId::new(100);
    let entries = section(|| {
        for _ in 1..50 {
            black_box(cache.channel_entries(server));
        }
        cache.channel_entries(server)
    });
    assert_eq!(entries.len(), 400);
    assert_eq!(entries.iter().filter(|row| row.depth == 2).count(), 100);
    assert_eq!(entries[2].channel.parent_id, Some(entries[1].channel.id));
}

fn writing_server() -> String {
    ready(
        json!({"guilds": [{"id": "100", "channels": [{"id": "10", "name": "writing", "type": 0}]}]}),
    )
}

fn message(id: u64) -> Value {
    json!({
        "id": id.to_string(), "channel_id": "10",
        "author": {"id": (100 + id % 25).to_string(), "username": format!("member{}", id % 25)},
        "content": format!("Here's the next draft of **chapter {id}**."),
        "timestamp": "2025-03-14T12:34:56Z"
    })
}

#[test]
fn merge_older_pages() {
    let channel = ChannelId::new(10);
    let pages: Vec<Vec<Message>> = (0..20)
        .rev()
        .map(|page| {
            (1..=50)
                .rev()
                .map(|index| serde_json::from_value(message(page * 50 + index)).unwrap())
                .collect()
        })
        .collect();

    let mut cache = Cache::default();
    section(|| {
        for page in pages {
            cache.merge_history(channel, page, false);
        }
    });
    let messages = cache.messages(channel).unwrap().entries();
    assert!(messages.iter().map(|m| m.message.id.get()).eq(1..=1000));
}

#[test]
fn apply_replayed_events() {
    let mut cache = Cache::default();
    dispatch(&mut cache, &writing_server()).unwrap();
    let mut frames = Vec::new();
    let mut send = |name, data| {
        frames.push(json!({"op": 0, "s": frames.len() + 2, "t": name, "d": data}).to_string());
    };
    for id in 1..=1000 {
        send("MESSAGE_CREATE", message(id));
        if id % 5 == 0 {
            send(
                "MESSAGE_UPDATE",
                json!({"id": id.to_string(), "channel_id": "10", "content": "Revised"}),
            );
        }
        if id % 8 == 0 {
            send(
                "MESSAGE_DELETE",
                json!({"id": (id - 1).to_string(), "channel_id": "10"}),
            );
        }
    }

    section(|| {
        for frame in &frames {
            dispatch(&mut cache, frame).unwrap();
        }
    });
    let channel = ChannelId::new(10);
    let messages = cache.messages(channel).unwrap();
    assert_eq!(messages.entries().len(), 875);
    assert_eq!(
        messages.get(MessageId::new(1000)).unwrap().message.content,
        "Revised"
    );
    assert!(cache.is_unread(cache.channel(channel).unwrap()));
}

#[test]
fn receive_messages_at_capacity() {
    let mut cache = Cache::default();
    dispatch(&mut cache, &writing_server()).unwrap();
    let channel = ChannelId::new(10);
    let history = (1..=2000)
        .rev()
        .map(|id| serde_json::from_value(message(id)).unwrap())
        .collect();
    cache.merge_history(channel, history, true);
    let frames: Vec<_> = (2001..=3000)
        .map(|id| json!({"op": 0, "s": id, "t": "MESSAGE_CREATE", "d": message(id)}).to_string())
        .collect();

    section(|| {
        for frame in &frames {
            dispatch(&mut cache, frame).unwrap();
        }
    });
    let history = cache.messages(channel).unwrap();
    assert!(!history.reached_start);
    assert!(!history.detached);
    assert!(
        history
            .entries()
            .iter()
            .map(|entry| entry.message.id.get())
            .eq(1001..=3000)
    );
}

#[test]
fn update_members_in_a_large_server() {
    let mut cache = Cache::default();
    dispatch(&mut cache, &writing_server()).unwrap();
    let member = |i: u32, game: u32| {
        json!({"member": {
            "user": {"id": (1000 + i).to_string(), "username": format!("member{i}")},
            "presence": {"status": "online", "client_status": {"desktop": "online"},
                "activities": [{"type": 0, "name": format!("Game {game}")}]}
        }})
    };
    let update = |seq: u32, op: Value| {
        json!({
            "op": 0, "s": seq, "t": "GUILD_MEMBER_LIST_UPDATE",
            "d": {"guild_id": "100", "id": "everyone", "online_count": 50_000,
                "member_count": 300_000, "groups": [{"id":"online","count":50_000}], "ops": [op]}
        })
        .to_string()
    };
    let mut rows = vec![json!({"group":{"id":"online"}})];
    rows.extend((1..100).map(|i| member(i, 0)));
    dispatch(
        &mut cache,
        &update(2, json!({"op":"SYNC","range":[0,99],"items":rows})),
    )
    .unwrap();
    let frames: Vec<_> = (1..=300)
        .map(|i| {
            let index = 1 + i % 99;
            update(
                i + 2,
                json!({"op":"UPDATE","index":index,"item":member(index, i)}),
            )
        })
        .collect();

    section(|| {
        for frame in &frames {
            dispatch(&mut cache, frame).unwrap();
        }
    });
    let list = cache.member_rows(GuildId::new(100));
    assert_eq!(list.len(), 50_001);
    assert!(matches!(&list[0], Some(ListItem::Group(group)) if group.count == 50_000));
    assert!(list[100].is_none());
    let last = cache.presence(UserId::new(1004)).unwrap();
    assert_eq!(last.activities[0]["name"], "Game 300");
}
