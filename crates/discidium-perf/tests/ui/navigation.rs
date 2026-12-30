use discidium_core::model::{ChannelId, MessageId};
use discidium_replay::{Entry, Recording};
use rune::{Key, KeyEvent, Mods};
use serde_json::json;

use crate::chat::{Chat, FRAME, history};

fn switch(chat: &mut Chat, query: &str) {
    chat.ui.key(KeyEvent {
        key: Key::Command('k'),
        mods: Mods::CMD,
    });
    chat.ui.frame(FRAME);
    assert!(
        chat.ui
            .state
            .client()
            .is_some_and(|client| client.switcher.is_some()),
        "shortcut did not open the switcher on {:?}",
        chat.ui.key_platform()
    );
    chat.type_text(query);
    chat.press(Key::Enter);
}

fn large_account() -> Option<Recording> {
    let mut recording = history();
    let ready = recording.entries.iter_mut().find_map(|entry| match entry {
        Entry::GatewayReceived { payload } if payload["t"] == "READY" => Some(&mut payload["d"]),
        Entry::GatewayConnected { .. }
        | Entry::GatewayReceived { .. }
        | Entry::GatewaySent { .. }
        | Entry::Http { .. } => None,
    })?;
    ready.as_object_mut()?.remove("user_settings_proto");
    for server in 0..100 {
        let base = 100_000 + 100 * server;
        let channels: Vec<_> = (1..=48)
            .map(|i| {
                json!({
                    "id": (base + i).to_string(), "type": 0, "position": i,
                    "name": format!("project-{server}-{i}"),
                })
            })
            .collect();
        ready["guilds"].as_array_mut()?.push(json!({
            "id": base.to_string(), "properties": {"name": format!("Workshop {server}")},
            "channels": channels,
        }));
    }
    for i in 0..200 {
        let user = (20_000 + i).to_string();
        ready["users"].as_array_mut()?.push(json!({
            "id": user, "username": format!("designer{i:03}")
        }));
        ready["private_channels"].as_array_mut()?.push(json!({
            "id": (30_000 + i).to_string(), "type": 1, "recipient_ids": [user],
            "last_message_id": (40_000 + i).to_string(),
        }));
    }

    Some(recording)
}

#[test]
fn scroll_large_server_list() {
    let mut chat = Chat::with_history(&large_account().unwrap()).unwrap();
    let (x, y) = chat.ui.find("rail-scroll").unwrap();
    let top = chat.ui.find("guild-2000").unwrap().1;
    chat.measure(2, |chat| {
        for _ in 0..32 {
            chat.ui.wheel(x, y, -96.0);
            chat.ui.frame(FRAME);
        }
    });
    let moved = top - chat.ui.find("guild-2000").unwrap().1;
    assert!(moved > 1500.0, "rail moved {moved} px");
}

#[test]
fn quick_switch_on_large_account() {
    let mut chat = Chat::with_history(&large_account().unwrap()).unwrap();
    {
        let cache = chat.ui.state.client().unwrap().session.cache();
        assert!(cache.known_channels() >= 100 * 48);
        assert!(cache.private_channels().len() >= 200);
        drop(cache);
    }
    chat.click("composer").unwrap();
    chat.press(Key::Text("I'll check the schedule".into()));
    let destinations = [
        ("scheduling", 4102, "msg-3303"),
        ("ada", 5000, "msg-5003"),
        ("general", 2101, "msg-3005"),
    ];
    let platform = chat.ui.key_platform();
    chat.ui.set_key_platform(rune::KeyPlatform::Mac);
    for (query, _, message) in destinations {
        switch(&mut chat, query);
        chat.until(query, |ui| ui.find(message).is_some()).unwrap();
        chat.settle();
    }

    chat.ui.set_key_platform(platform);
    chat.measure(3 * 36 + 8, |chat| {
        for _ in 0..3 {
            for (query, channel, message) in destinations {
                switch(chat, query);
                let client = chat.ui.state.client().unwrap();
                assert_eq!(client.channel, Some(ChannelId::new(channel)));
                assert!(client.switcher.is_none());
                assert!(chat.ui.find(message).is_some());
            }
        }
    });
    assert_eq!(
        chat.ui.state.client().unwrap().composer.text,
        "I'll check the schedule"
    );
}

#[test]
fn browse_cached_profile() {
    let mut chat = Chat::open().unwrap();
    chat.ui.state.replay_server().unwrap().dispatch(
        "PRESENCE_UPDATE",
        json!({"user": {"id": "1001"}, "guild_id": "2000", "status": "online",
            "activities": [{"type": 0, "name": "Block Game", "details": "Exploring a cave"}]}),
    );
    chat.until("member list", |ui| ui.find("member-1001").is_some())
        .unwrap();
    chat.click("member-1001").unwrap();
    chat.until("profile", |ui| {
        ui.state
            .client()
            .unwrap()
            .snapshot
            .profile
            .as_ref()
            .is_some_and(|profile| {
                profile.banner.is_some()
                    && profile
                        .playing
                        .first()
                        .is_some_and(|game| game.since_ms.is_none())
            })
    })
    .unwrap();
    chat.click("profile-picture").unwrap();
    assert!(chat.ui.find("connection-verified-0").is_some());
    chat.click("profile-close").unwrap();
    chat.settle();

    chat.measure(3 * 6 * 4 + 8, |chat| {
        for _ in 0..4 {
            chat.click("member-1001").unwrap();
            chat.click("profile-picture").unwrap();
            assert!(chat.ui.find("connection-verified-0").is_some());
            chat.click("profile-tab-activity").unwrap();
            assert!(chat.ui.find("profile-pane-Activity").is_some());
            chat.click("profile-tab-friends").unwrap();
            assert!(chat.ui.find("profile-friend-1002").is_some());
            chat.click("profile-tab-servers").unwrap();
            assert!(chat.ui.find("profile-server-4000").is_some());
            chat.click("profile-close").unwrap();
        }
    });
    assert!(chat.ui.state.client().unwrap().profile.is_none());
    assert!(chat.ui.find("msg-3005").is_some());
}

#[test]
fn browse_search_results_and_jump() {
    let recording = history();
    let matches: Vec<_> = recording
        .entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Http { path, response, .. } if path.starts_with("/channels/2101/messages?") => {
                response.as_array()
            }
            Entry::GatewayConnected { .. }
            | Entry::GatewayReceived { .. }
            | Entry::GatewaySent { .. }
            | Entry::Http { .. } => None,
        })
        .flatten()
        .filter(|message| message["content"].as_str().unwrap().contains("new version"))
        .map(|message| json!([message]))
        .collect();
    assert_eq!(matches.len(), 80);
    let mut chat = Chat::with_history(&recording).unwrap();
    chat.ui.state.replay_server().unwrap().respond(
        "GET",
        "/guilds/2000/messages/search?content=version",
        200,
        json!({"total_results": matches.len(), "messages": &matches[..25]}),
    );
    chat.click("search").unwrap();
    chat.type_text("version");
    chat.press(Key::Enter);
    chat.until("search results", |ui| ui.find("search-hit-3005").is_some())
        .unwrap();
    chat.settle();
    let search = chat.ui.state.client().unwrap().search().unwrap();
    assert_eq!(search.results.hits().len(), 25);
    let results = chat.ui.find("search-results").unwrap();
    chat.measure(12, |chat| {
        chat.scroll_down(results);
        chat.click("search-hit-2885").unwrap();
        chat.settle();
    });
    assert_eq!(
        chat.ui.state.client().unwrap().highlight,
        Some(MessageId::new(2885))
    );
    assert!(chat.ui.find("msg-2885").is_some());
    assert!(chat.ui.find("search-panel").is_some());
}
