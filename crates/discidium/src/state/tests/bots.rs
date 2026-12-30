use super::*;
use crate::settings::Landing;

fn bot(data: &std::path::Path) -> Harness {
    let mut h = Harness::build_in(Recording::demo(), None, Some(data.to_owned()));
    h.frames_until(connected);
    h.change(|state| state.screen = Screen::Starting);
    h.state().backend.replay.as_ref().unwrap().respond(
        "GET",
        "/applications/@me",
        200,
        json!({"flags": 0}),
    );
    h.change(|state| state.sign_in(AccountKind::Bot, "bot".to_owned()));
    h.frames_until(connected);
    h
}

fn is_listed(rt: &Runtime<State>) -> bool {
    rt.state
        .client()
        .unwrap()
        .snapshot
        .channels
        .iter()
        .any(|channel| channel.id == ChannelId::new(8800))
}

#[test]
fn a_bot_keeps_its_conversations_after_a_restart() {
    let data = tempfile::tempdir().unwrap();
    let mut h = bot(data.path());
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        json!({"id": "8801", "channel_id": "8800", "content": "hi bot", "type": 0,
            "author": {"id": "1001", "username": "ada"},
            "timestamp": "2026-11-30T18:04:00.000000+00:00"}),
    );
    let file = data.path().join("bot-conversations.json");
    h.frames_until(|_| std::fs::read_to_string(&file).is_ok_and(|text| text.contains("8800")));

    let mut h = bot(data.path());
    h.frames_until(|rt| {
        rt.state
            .backend
            .replay
            .as_ref()
            .unwrap()
            .requests()
            .iter()
            .any(|request| request.path == "/channels/8800")
    });
    h.change(|state| state.close_dm(ChannelId::new(8800)));
    assert!(!std::fs::read_to_string(&file).unwrap().contains("8800"));
    assert!(!is_listed(&h.rt));
}

#[test]
fn a_bot_that_cannot_see_members_says_why() {
    let data = tempfile::tempdir().unwrap();
    let mut h = bot(data.path());
    assert!(h.rt.find("friends-entry").is_none(), "bots have no friends");
    assert!(h.rt.find("bot-home").is_some());
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("members").is_some());
    assert!(
        h.texts()
            .iter()
            .any(|text| text.contains("Server Members Intent"))
    );
}

#[test]
fn bot_threads_keep_the_intent_based_member_list() {
    let data = tempfile::tempdir().unwrap();
    let mut h = bot(data.path());
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("channel-2110").is_some());
    h.click("channel-2110");
    h.frames_until(|rt| rt.find("msg-3102").is_some());
    assert!(
        h.texts()
            .iter()
            .any(|text| text.contains("Server Members Intent"))
    );
    assert!(
        !servers::fake(h.state())
            .sent()
            .iter()
            .any(|payload| payload["op"] == 37)
    );
}

#[test]
fn a_bot_finds_someone_by_name_and_opens_their_dm() {
    let data = tempfile::tempdir().unwrap();
    let mut h = bot(data.path());
    let channels = "/users/@me/channels";
    let opened = json!({"id": "8900", "type": 1,
        "recipients": [{"id": "77", "username": "zelda"}]});
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.respond("POST", channels, 200, opened);
    h.click("new-conversation");
    h.rt.key(KeyEvent {
        key: Key::Text("zel".into()),
        mods: Mods::default(),
    });
    h.frames_until(|rt| {
        let fake = rt.state.backend.replay.as_ref().unwrap();
        let asked =
            |payload: &serde_json::Value| payload["op"] == 8 && payload["d"]["query"] == "zel";
        fake.sent().iter().any(asked)
    });
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "GUILD_MEMBERS_CHUNK",
        json!({"guild_id": "2000", "chunk_index": 0, "chunk_count": 1, "members": [
            {"user": {"id": "77", "username": "zelda"}, "roles": []},
        ]}),
    );
    h.frames_until(|rt| rt.find("switch-person-77").is_some());
    h.click("switch-person-77");
    h.frames_until(|rt| rt.state.client().unwrap().channel == Some(ChannelId::new(8900)));
    assert_eq!(
        posted(&h.rt, "POST", channels),
        [json!({"recipient_id": "77"})]
    );
}

#[test]
fn a_bot_sees_its_own_game_come_and_go() {
    let data = tempfile::tempdir().unwrap();
    let h = bot(data.path());
    let session = &h.state().client().unwrap().session;
    let playing = || {
        let me = session.cache().me().unwrap().id;
        let presence = session.cache().presence(me).cloned();
        presence
            .unwrap()
            .activities
            .iter()
            .any(|activity| activity["name"] == "Test Game")
    };
    let play = |games: &[&str]| {
        let activities = games
            .iter()
            .map(|name| json!({"name": name, "type": 0}))
            .collect();
        session
            .update_presence(|presence| presence.activities = activities)
            .unwrap();
    };
    play(&["Test Game"]);
    assert!(playing());
    play(&[]);
    assert!(!playing());
}

#[test]
fn bots_are_not_offered_video() {
    let data = tempfile::tempdir().unwrap();
    let mut h = bot(data.path());
    h.click("guild-2000");
    h.click("channel-2201");
    h.frames_until(|rt| rt.find("tile-camera-1002").is_some() && rt.state.call_here().is_some());
    h.rt.frame(0.0);
    assert!(h.texts().iter().any(|text| text == "LIVE"));
    assert!(h.rt.find("live-1002").is_none());
    assert!(h.rt.find("watch-1002").is_none());
    let scene = h.state().scene().unwrap();
    assert!(scene.tiles.iter().all(|tile| !tile.showing.is_video()));
}

#[test]
fn a_bot_picks_gifs_and_stickers_and_keeps_its_emoji_counts() {
    let data = tempfile::tempdir().unwrap();
    let mut h = bot(data.path());
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("emoji-button");
    h.click("picker-gifs");
    h.frames_until(|rt| rt.find("gif-trending").is_some());
    assert!(h.rt.find("gif-favorites").is_none());
    h.click("gif-trending");
    h.frames_until(|rt| rt.find("gif-0").is_some());
    h.click("gif-0");
    let path = "/channels/2101/messages";
    h.frames_until(|rt| !posted(rt, "POST", path).is_empty());

    h.click("emoji-button");
    h.click("picker-stickers");
    h.frames_until(|rt| rt.find("sticker-7301").is_some());
    let panel = h.state().client().unwrap().emoji.as_ref().unwrap();
    let ids: Vec<&str> = panel
        .stickers
        .sections
        .iter()
        .map(|section| section.id.as_str())
        .collect();
    assert_eq!(ids, ["server-2000", "pack-7300", "pack-7400"]);
    h.click("sticker-7101");
    h.frames_until(|rt| posted(rt, "POST", path).len() == 2);

    h.change(|state| state.composer_field().insert("🔥"));
    h.change(State::send);
    let file = data.path().join("emoji-uses.json");
    h.frames_until(|_| std::fs::read_to_string(&file).is_ok_and(|text| text.contains("fire")));
    let settings = "/users/@me/settings-proto/2";
    assert!(posted(&h.rt, "GET", settings).is_empty());
    assert!(posted(&h.rt, "POST", "/gifs/select").is_empty());

    let mut h = bot(data.path());
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("emoji-button");
    h.click("picker-emoji");
    assert!(h.rt.find("fold-frequent").is_some());
}

#[test]
fn a_bot_waits_for_its_conversations_before_opening_the_latest() {
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("bot-conversations.json");
    std::fs::write(&file, r#"{"1000": ["8800", "8801"]}"#).unwrap();
    let mut h = Harness::build_in(Recording::demo(), None, Some(data.path().to_owned()));
    h.frames_until(connected);
    h.change(|state| {
        state.change_settings(|settings| settings.landing = Landing::LatestConversation);
        state.screen = Screen::Starting;
    });
    let replay = h.state().backend.replay.as_ref().unwrap();
    for (channel, newest) in [("8800", "9000000"), ("8801", "9900000")] {
        replay.respond(
            "GET",
            &format!("/channels/{channel}"),
            200,
            json!({"id": channel, "type": 1, "last_message_id": newest,
                "recipients": [{"id": "1001", "username": "ada"}]}),
        );
    }
    h.change(|state| state.sign_in(AccountKind::Bot, "bot".to_owned()));
    h.frames_until(|rt| {
        let client = rt.state.client();
        client.is_some_and(|client| client.channel == Some(ChannelId::new(8801)))
    });
    h.change(State::toggle_switcher);
    let client = h.state().client().unwrap();
    let hits = &client.switcher.as_ref().unwrap().hits;
    assert!(
        hits.iter()
            .any(|hit| hit.target == Target::Channel(ChannelId::new(8800)))
    );
}

#[test]
fn restoring_bot_dms_refreshes_only_the_selected_conversation() {
    let data = tempfile::tempdir().unwrap();
    let mut h = bot(data.path());
    let fake = h.state().backend.replay.as_ref().unwrap();
    for (id, message, user) in [("8800", "8901", "1001"), ("8801", "8900", "1002")] {
        let author = json!({"id":user, "username":"friend"});
        fake.dispatch(
            "MESSAGE_CREATE",
            json!({
                "id":message, "channel_id":id, "author":author, "content":"cached",
                "timestamp":"2026-11-30T12:00:00+00:00",
            }),
        );
        fake.respond(
            "GET",
            &format!("/channels/{id}"),
            200,
            json!({
                "id":id, "type":1, "recipients":[author], "last_message_id":message,
            }),
        );
    }
    let selected = ChannelId::new(8801);
    let other = ChannelId::new(8800);
    let path = "/channels/8801/messages?limit=50";
    fake.respond("GET", path, 200, json!([]));
    let file = data.path().join("bot-conversations.json");
    h.frames_until(|_| {
        std::fs::read_to_string(&file)
            .is_ok_and(|text| text.contains("8801") && text.contains("8800"))
    });
    h.change(|state| state.open_direct(selected));
    let session = h.state().client().unwrap().session.clone();
    h.frames_until(|_| {
        session
            .cache()
            .messages(selected)
            .is_some_and(|m| m.history_loaded)
    });
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "READY",
        json!({
            "user":{"id":"1000","username":"bot","bot":true}, "session_id":"reconnected",
        }),
    );
    h.frames_until(|rt| {
        posted(rt, "GET", path).len() == 2
            && session
                .cache()
                .messages(selected)
                .is_some_and(|m| m.history_loaded)
    });
    assert!(session.cache().history_stale(other));
    assert!(!session.history_loading(other));
    assert_eq!(h.state().client().unwrap().channel, Some(selected));
    assert!(posted(&h.rt, "GET", "/channels/8800/messages?limit=50").is_empty());
    assert_eq!(
        session.cache().messages(other).unwrap().entries()[0]
            .message
            .content,
        "cached"
    );
}
