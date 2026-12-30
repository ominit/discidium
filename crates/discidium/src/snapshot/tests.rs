use discidium_core::{Outgoing, Unsent};
use discidium_replay::Recording;
use rune::HourCycle;

use super::*;
use crate::demo;

fn snapshot(place: Place, channel: Option<u64>) -> Snapshot {
    let cache = demo::cache(&Recording::demo());
    build(
        &cache,
        &Focus::at(place, channel.map(ChannelId::new)),
        Instant::now(),
        &Today::now(HourCycle::H24),
    )
}

#[test]
fn home_lists_direct_messages_with_presence() {
    let home = snapshot(Place::Home, None);
    assert!(home.home_selected);
    assert_eq!(home.sidebar_title, "Direct Messages");
    let dms: Vec<(&str, Option<Status>)> = home
        .channels
        .iter()
        .map(|item| (item.label.as_str(), item.status))
        .collect();
    assert_eq!(dms, [("Ada", Some(Status::Online)), ("Grace, linus", None)]);
    assert_eq!(home.me.unwrap().name, "You");
}

#[test]
fn guild_channels_follow_categories() {
    let guild = snapshot(Place::Guild(GuildId::new(2000)), Some(2101));
    assert_eq!(guild.sidebar_title, "Rust Corner");
    let rows: Vec<(&str, ChannelLook, bool)> = guild
        .channels
        .iter()
        .map(|item| (item.label.as_str(), item.look, item.selected))
        .collect();
    assert_eq!(
        rows,
        [
            ("Text Channels", ChannelLook::Category, false),
            ("general", ChannelLook::Text, true),
            ("parser rewrite", ChannelLook::Thread, false),
            ("help", ChannelLook::Text, false),
            ("announcements", ChannelLook::Announcement, false),
            ("showcase", ChannelLook::Forum, false),
            ("Voice Channels", ChannelLook::Category, false),
            ("Lounge", ChannelLook::Voice, false),
        ]
    );
    assert!(guild.guilds().next().unwrap().selected);
}

#[test]
fn groups_messages_by_author() {
    let guild = snapshot(Place::Guild(GuildId::new(2000)), Some(2101));
    let channel = guild.channel.unwrap();
    assert_eq!(channel.title, "general");
    assert_eq!(channel.placeholder, "Message #general");
    assert_eq!(channel.topic.as_deref(), Some("Anything goes"));
    let authors: Vec<(&str, bool)> = channel
        .messages
        .iter()
        .map(|message| (message.author.as_str(), message.header))
        .collect();
    assert_eq!(
        authors,
        [
            ("helperbot", true),
            ("You", true),
            ("Ada", true),
            ("linus", true),
            ("Grace", true),
        ]
    );
    assert!(channel.history_loaded);
}

#[test]
fn consecutive_messages_from_one_author_share_a_header() {
    let mut cache = demo::cache(&Recording::demo());
    let channel = ChannelId::new(2101);
    let first = MessageId::from_timestamp_ms(1_800_000_000_000);
    let second = MessageId::from_timestamp_ms(1_800_000_060_000);
    for id in [first, second] {
        let message = Outgoing::new(channel, "hi".to_owned());
        cache.keep_unsent(
            id,
            Unsent {
                message,
                error: None,
            },
        );
    }
    let view = build(
        &cache,
        &Focus::at(Place::Guild(GuildId::new(2000)), Some(channel)),
        Instant::now(),
        &Today::now(HourCycle::H24),
    )
    .channel
    .unwrap();
    let last_two: Vec<(bool, &Delivery)> = view
        .messages
        .iter()
        .rev()
        .take(2)
        .map(|message| (message.header, &message.delivery))
        .collect();
    assert_eq!(
        last_two,
        [(false, &Delivery::Pending), (true, &Delivery::Pending)]
    );
}

#[test]
fn direct_messages_are_titled_by_recipient() {
    let home = snapshot(Place::Home, Some(5000));
    let channel = home.channel.unwrap();
    assert_eq!(channel.title, "Ada");
    assert_eq!(channel.placeholder, "Message @Ada");
    assert_eq!(channel.messages.len(), 2);
}

#[test]
fn reports_where_people_are_online() {
    let home = snapshot(Place::Home, None);
    let ada = home
        .channels
        .iter()
        .find(|item| item.label == "Ada")
        .unwrap();
    assert!(
        ada.platforms
            .iter()
            .eq([(Platform::Desktop, Status::Online)])
    );
    let cache = demo::cache(&Recording::demo());
    assert!(
        platforms(&cache, UserId::new(1002))
            .iter()
            .eq([(Platform::Mobile, Status::Idle)])
    );
    assert!(
        platforms(&cache, UserId::new(1004))
            .iter()
            .eq([(Platform::Web, Status::Online)])
    );
    assert!(platforms(&cache, UserId::new(1003)).iter().next().is_none());
}

#[test]
fn renders_markdown_and_embeds() {
    let guild = snapshot(Place::Guild(GuildId::new(2000)), Some(2102));
    let messages = guild.channel.unwrap().messages;
    let grace = messages
        .iter()
        .find(|message| message.author == "Grace")
        .unwrap();
    assert!(
        grace
            .formatted
            .text
            .starts_with("Use Rc<RefCell<T>> only if you really need")
    );
    let embed = messages
        .iter()
        .find_map(|message| message.embeds.first())
        .unwrap();
    assert_eq!(embed.title.as_deref(), Some("Common borrow checker errors"));
    assert_eq!(embed.color, Some(5_793_266));
    assert_eq!(
        embed.fields.first().map(|(name, _)| name.as_str()),
        Some("E0502")
    );
}

#[test]
fn fits_previews_in_the_box() {
    let fit_preview = |width: u32, height: u32| {
        let item = media::media_preview(&serde_json::json!({
            "url":"https://example.invalid/photo.jpg", "width":width, "height":height
        }))
        .unwrap();
        (item.width, item.height)
    };
    assert_eq!(fit_preview(200, 100), (200, 100));
    assert_eq!(fit_preview(1600, 900), (400, 225));
    assert_eq!(fit_preview(900, 1600), (168, 300));
    assert_eq!(fit_preview(10_000, 1), (400, 1));
}

#[test]
fn marks_the_first_message_of_each_day() {
    let guild = snapshot(Place::Guild(GuildId::new(2000)), Some(2101));
    let days: Vec<bool> = guild
        .channel
        .unwrap()
        .messages
        .iter()
        .map(|message| message.day.is_some())
        .collect();
    assert_eq!(days, [true, false, false, false, false]);
}

#[test]
fn read_only_channels_block_the_composer() {
    let mut cache = demo::cache(&Recording::demo());
    let raw = serde_json::value::RawValue::from_string(
        serde_json::json!({
            "id": "2103", "type": 5, "name": "announcements", "guild_id": "2000", "parent_id": "2100",
            "permission_overwrites": [{"id": "2000", "type": 0, "allow": "0", "deny": (1u64 << 11).to_string()}],
        })
        .to_string(),
    )
    .unwrap();
    cache.apply(&discidium_core::model::gateway::Event::parse("CHANNEL_UPDATE", &raw).unwrap());
    cache.apply(
        &discidium_core::model::gateway::Event::parse(
            "GUILD_ROLE_CREATE",
            &serde_json::value::RawValue::from_string(
                r#"{"guild_id":"2000","role":{"id":"2000","permissions":"3072"}}"#.to_owned(),
            )
            .unwrap(),
        )
        .unwrap(),
    );
    cache.apply(
        &discidium_core::model::gateway::Event::parse(
            "GUILD_MEMBER_UPDATE",
            &serde_json::value::RawValue::from_string(
                r#"{"guild_id":"2000","user":{"id":"1000","username":"you"},"roles":[]}"#
                    .to_owned(),
            )
            .unwrap(),
        )
        .unwrap(),
    );
    cache.apply(
        &discidium_core::model::gateway::Event::parse(
            "GUILD_UPDATE",
            &serde_json::value::RawValue::from_string(
                r#"{"id":"2000","owner_id":"1001"}"#.to_owned(),
            )
            .unwrap(),
        )
        .unwrap(),
    );
    let view = |id: u64| {
        build(
            &cache,
            &Focus::at(Place::Guild(GuildId::new(2000)), Some(ChannelId::new(id))),
            Instant::now(),
            &Today::now(HourCycle::H24),
        )
        .channel
        .unwrap()
        .can_send
    };
    assert!(!view(2103));
    assert!(view(2101));
}

#[test]
fn describes_system_messages_and_stickers() {
    let mut cache = demo::cache(&Recording::demo());
    let raw = |value: serde_json::Value| {
        serde_json::value::RawValue::from_string(value.to_string()).unwrap()
    };
    for message in [
        serde_json::json!({"id": "7000", "channel_id": "2101", "author": {"id": "1003", "username": "linus"}, "content": "", "timestamp": "", "type": 7}),
        serde_json::json!({"id": "7001", "channel_id": "2101", "author": {"id": "1001", "username": "ada", "global_name": "Ada"}, "content": "", "timestamp": "", "type": 0, "sticker_items": [{"id": "1", "name": "wave", "format_type": 1}]}),
        serde_json::json!({"id": "7002", "channel_id": "2101", "author": {"id": "1001", "username": "ada", "global_name": "Ada"}, "content": "", "timestamp": "", "type": 0, "sticker_items": [{"id": "2", "name": "dance", "format_type": 3}]}),
    ] {
        cache.apply(
            &discidium_core::model::gateway::Event::parse("MESSAGE_CREATE", &raw(message)).unwrap(),
        );
    }
    let view = build(
        &cache,
        &Focus::at(Place::Guild(GuildId::new(2000)), Some(ChannelId::new(2101))),
        Instant::now(),
        &Today::now(HourCycle::H24),
    )
    .channel
    .unwrap();
    let last_three: Vec<(&str, usize)> = view
        .messages
        .iter()
        .rev()
        .take(3)
        .map(|message| (message.content.as_str(), message.stickers.len()))
        .collect();
    assert_eq!(
        last_three,
        [("", 1), ("", 1), ("linus joined the server.", 0)]
    );
}

#[test]
fn the_rail_follows_server_folders() {
    let home = snapshot(Place::Home, None);
    let shape: Vec<String> = home
        .rail
        .iter()
        .map(|item| match item {
            RailItem::Guild(guild) => guild.name.clone(),
            RailItem::Folder(folder) => format!(
                "{}: {}",
                folder.name,
                folder
                    .guilds
                    .iter()
                    .map(|guild| guild.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        })
        .collect();
    assert_eq!(shape, ["Rust Corner", "Hobbies: Game Night, Book Club"]);
    assert_eq!(
        home.custom_status.as_deref(),
        Some("Reading about lifetimes")
    );
}

#[test]
fn marks_new_messages_mentions_and_role_colors() {
    let cache = demo::cache(&Recording::demo());
    let view = build(
        &cache,
        &Focus {
            unread_from: Some(MessageId::new(3003)),
            ..Focus::at(Place::Guild(GuildId::new(2000)), Some(ChannelId::new(2101)))
        },
        Instant::now(),
        &Today::now(HourCycle::H24),
    )
    .channel
    .unwrap();
    let rows: Vec<(u64, bool, bool, Option<u32>)> = view
        .messages
        .iter()
        .map(|message| {
            (
                message.id.get(),
                message.new_divider,
                message.mentioned,
                message.author_color,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (3001, false, false, Some(3_447_003)),
            (3002, false, false, None),
            (3003, false, false, Some(15_105_570)),
            (3004, true, false, None),
            (3005, false, true, Some(15_105_570)),
        ]
    );
}

#[test]
fn home_lists_friends_and_requests() {
    let home = snapshot(Place::Home, None);
    let friends: Vec<(&str, RelationshipKind, Status)> = home
        .friends
        .iter()
        .map(|friend| (friend.name.as_str(), friend.kind, friend.status))
        .collect();
    assert_eq!(
        friends,
        [
            ("Ada", RelationshipKind::Friend, Status::Online),
            ("Alan", RelationshipKind::Outgoing, Status::Offline),
            ("Grace", RelationshipKind::Friend, Status::Idle),
            ("linus", RelationshipKind::Incoming, Status::Offline),
        ]
    );
    let online: Vec<&str> = home
        .friends
        .iter()
        .filter(|friend| friend.shown_in(FriendsTab::Online))
        .map(|friend| friend.name.as_str())
        .collect();
    assert_eq!(online, ["Ada", "Grace"]);
    assert!(
        snapshot(Place::Guild(GuildId::new(2000)), None)
            .friends
            .is_empty()
    );
}

#[test]
fn voice_channels_list_who_is_connected() {
    let guild = snapshot(Place::Guild(GuildId::new(2000)), Some(2101));
    let lounge = guild
        .channels
        .iter()
        .find(|item| item.label == "Lounge")
        .unwrap();
    let voice: Vec<(&str, bool, bool)> = lounge
        .voice
        .iter()
        .map(|user| (user.name.as_str(), user.muted, user.streaming))
        .collect();
    assert_eq!(voice, [("Grace", false, true), ("Ada", true, false)]);
}

#[test]
fn embeds_keep_their_images_and_links() {
    let rich = embed_item(&serde_json::json!({
        "type": "rich",
        "title": "Release notes",
        "url": "https://example.com/notes",
        "thumbnail": {"url": "https://example.com/t.png", "proxy_url": "https://media.example.com/t.png", "width": 400, "height": 400},
    }), &Names::none())
    .unwrap();
    assert_eq!(rich.url.as_deref(), Some("https://example.com/notes"));
    let thumbnail = rich.thumbnail.unwrap();
    assert!(
        thumbnail
            .url
            .starts_with("https://media.example.com/t.png?width=")
    );
    assert!(!rich.media_only);

    let picture = embed_item(
        &serde_json::json!({
            "type": "image",
            "url": "https://example.com/cat.png",
            "thumbnail": {"url": "https://example.com/cat.png", "width": 2000, "height": 1000},
        }),
        &Names::none(),
    )
    .unwrap();
    assert!(picture.media_only);
    assert!(
        picture
            .thumbnail
            .is_some_and(|preview| preview.width <= 400)
    );

    assert!(embed_item(&serde_json::json!({"type": "image", "thumbnail": {"url": "http://insecure.example.com/x.png", "width": 1, "height": 1}}), &Names::none()).is_none());
}

#[test]
fn typing_expires_in_the_conversation_and_sidebar_at_the_same_instant() {
    let mut cache = demo::cache(&Recording::demo());
    let channel = ChannelId::new(2101);
    let focus = Focus::at(Place::Guild(GuildId::new(2000)), Some(channel));
    let today = Today::now(HourCycle::H24);
    let view = |now, cache: &Cache| build(cache, &focus, now, &today);
    let sidebar = |snapshot: &Snapshot| {
        snapshot
            .channels
            .iter()
            .find(|row| row.id == channel)
            .unwrap()
            .typing
    };
    let before = Instant::now();
    let data = serde_json::value::to_raw_value(&serde_json::json!({
        "channel_id": channel, "user_id": "1001", "timestamp": 1
    }))
    .unwrap();
    cache.apply(&discidium_core::model::gateway::Event::parse("TYPING_START", &data).unwrap());
    let active = view(before, &cache);
    let until = active.typing_expires.unwrap();
    assert!(until > before && sidebar(&active));
    assert_eq!(
        active.channel.unwrap().typing.as_deref(),
        Some("Ada is typing...")
    );
    let expired = view(until, &cache);
    assert!(!sidebar(&expired));
    assert!(expired.channel.unwrap().typing.is_none());
    assert!(expired.typing_expires.is_none());
}

#[test]
fn age_updates_follow_relative_times_in_messages_and_embeds() {
    let mut cache = demo::cache(&Recording::demo());
    let channel = ChannelId::new(2101);
    let focus = Focus::at(Place::Guild(GuildId::new(2000)), Some(channel));
    let view = |cache: &Cache| build(cache, &focus, Instant::now(), &Today::now(HourCycle::H24));
    cache.reset_messages(channel);
    let add = |cache: &mut Cache, id: &str, content: &str, description: &str| {
        cache.confirm_sent(
            serde_json::from_value(serde_json::json!({
                "id": id, "channel_id": channel, "content": content, "timestamp": "",
                "author": {"id": "1001", "username": "ada"},
                "embeds": [{"type": "rich", "description": description}]
            }))
            .unwrap(),
        );
    };

    add(&mut cache, "7000", "<t:1800000000:t>", "no countdown");
    assert_eq!(view(&cache).age_step(1_800_000_000_000), None);
    add(&mut cache, "7001", "<t:1800000000:R>", "<t:1800000300:R>");
    let snapshot = view(&cache);
    for at in [1_800_000_000, 1_800_000_300] {
        assert_eq!(snapshot.age_step((at - 61) * 1000), Some(60_000));
        assert_eq!(snapshot.age_step((at - 60) * 1000), Some(1_000));
        assert_eq!(snapshot.age_step((at + 60) * 1000), Some(1_000));
        assert_eq!(snapshot.age_step((at + 61) * 1000), Some(60_000));
    }

    cache.remove_message(channel, MessageId::new(7001));
    assert_eq!(view(&cache).age_step(1_800_000_000_000), None);
    add(&mut cache, "2110", "thread starter", "no countdown");
    assert_eq!(view(&cache).age_step(1_800_000_000_000), Some(60_000));
}

#[test]
fn a_thread_opens_with_the_message_it_started_from() {
    let mut cache = demo::cache(&Recording::demo());
    let sam = serde_json::json!({"id": "1002", "username": "sam"});
    let rows = |cache: &Cache| {
        build(
            cache,
            &Focus::at(Place::Guild(GuildId::new(2000)), Some(ChannelId::new(2110))),
            Instant::now(),
            &Today::now(HourCycle::H24),
        )
        .channel
        .unwrap()
        .messages
    };
    let starter = |id: &str, original: serde_json::Value| -> discidium_core::model::Message {
        serde_json::from_value(serde_json::json!({
            "id": id, "channel_id": "2110", "type": 21, "content": "", "timestamp": "",
            "author": {"id": "1000", "username": "you"}, "referenced_message": original,
        }))
        .unwrap()
    };
    let original = serde_json::json!({
        "id": "2110", "channel_id": "2101", "content": "the parser is slow", "timestamp": "",
        "author": sam, "reactions": [{"emoji": {"id": null, "name": "👍"}, "count": 1, "me": false}],
    });
    cache.reset_messages(ChannelId::new(2110));
    cache.merge_history(
        ChannelId::new(2110),
        vec![
            starter("9000", original),
            starter("9001", serde_json::Value::Null),
        ],
        true,
    );
    let mut parent = starter("2110", serde_json::Value::Null);
    let shown = rows(&cache);
    assert_eq!(shown[0].id, MessageId::new(9000));
    assert_eq!(shown[0].content, "the parser is slow");
    assert_eq!(shown[0].author_id, UserId::new(1002));
    assert!(shown[0].starter && !shown[0].own && shown[0].reply.is_none());
    assert!(shown[0].reactions.is_empty() && shown[0].thread.is_none());
    assert!(!shown[1].starter);
    assert_eq!(shown[1].system, Some(SystemKind::Thread));

    parent.kind = 0;
    parent.channel_id = ChannelId::new(2101);
    parent.content = "the parser is slow".to_owned();
    cache.merge_history(ChannelId::new(2101), vec![parent], false);
    let shown = rows(&cache);
    assert_eq!(shown[1].id, MessageId::new(9001));
    assert_eq!(shown[1].content, "the parser is slow");
}

#[test]
fn a_video_shows_a_still_picture_and_opens_outside() {
    let attachment = serde_json::from_value(serde_json::json!({
        "id": "1", "filename": "clip.mp4", "content_type": "video/mp4", "size": 10,
        "url": "https://cdn.discordapp.com/attachments/1/2/clip.mp4?ex=1",
        "proxy_url": "https://media.discordapp.net/attachments/1/2/clip.mp4?ex=1",
        "width": 1920, "height": 1080,
    }))
    .unwrap();
    let item = attachment_item(&attachment, false);
    assert!(item.video && item.full.is_none() && item.sound.is_none());
    assert_eq!(
        item.preview.unwrap().url,
        "https://media.discordapp.net/attachments/1/2/clip.mp4?ex=1&width=800&height=450&format=webp"
    );
}

#[test]
fn an_ended_poll_names_its_winner() {
    let line = |fields: serde_json::Value| {
        let mut cache = demo::cache(&Recording::demo());
        let message = serde_json::json!({
            "id": "7000", "channel_id": "2101", "content": "", "timestamp": "", "type": 46,
            "author": {"id": "1001", "username": "ada", "global_name": "Ada"},
            "embeds": [{"type": "poll_result", "fields": fields}],
        });
        let raw = serde_json::value::RawValue::from_string(message.to_string()).unwrap();
        let event = discidium_core::model::gateway::Event::parse("MESSAGE_CREATE", &raw);
        cache.apply(&event.unwrap());
        let place = Place::Guild(GuildId::new(2000));
        let focus = Focus::at(place, Some(ChannelId::new(2101)));
        let view = build(&cache, &focus, Instant::now(), &Today::now(HourCycle::H24));
        view.channel.unwrap().messages.pop().unwrap().content
    };
    assert_eq!(
        line(serde_json::json!([
            {"name": "poll_question_text", "value": "Lunch?"},
            {"name": "victor_answer_votes", "value": "3"},
            {"name": "total_votes", "value": "4"},
            {"name": "victor_answer_text", "value": "Soup"},
            {"name": "victor_answer_emoji_name", "value": "🔥"},
        ])),
        "Ada's poll has ended: Lunch? The winner is 🔥 Soup with 75%."
    );
    assert_eq!(
        line(serde_json::json!([
            {"name": "poll_question_text", "value": "Lunch?"},
            {"name": "total_votes", "value": "0"},
        ])),
        "Ada's poll has ended: Lunch? Nobody voted."
    );
}
