use super::*;

mod accounts;
use crate::settings::Landing;

fn populated(dir: &tempfile::TempDir) -> Harness {
    let mut h = Harness::build_in(Recording::demo(), None, Some(dir.path().to_owned()));
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("channel-2102");
    h.frames_until(|rt| rt.find("msg-3203").is_some());
    h.click("home");
    h.click("channel-5000");
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .snapshot
            .channel
            .as_ref()
            .is_some_and(|view| view.history_loaded && !view.messages.is_empty())
    });
    h.click("guild-2000");
    h
}

fn offline(dir: &tempfile::TempDir, token: &str) -> Harness {
    offline_with(dir, token, Recording::demo())
}

fn offline_with(dir: &tempfile::TempDir, token: &str, recording: Recording) -> Harness {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let replay = runtime.block_on(FakeDiscord::start(&recording)).unwrap();
    let mut rt = crate::headless::open(Backend {
        data_dir: Some(dir.path().to_owned()),
        ..crate::headless::offline(runtime.handle().clone())
    });
    rt.state.backend.replay = Some(Arc::new(replay));
    rt.state.awaiting_properties = Some(Vec::new());
    rt.state.settings.landing = Landing::LastPlace;
    rt.state
        .receive(Inbox::StoredAccounts(Some(vec![SavedAccount {
            account: Account {
                kind: AccountKind::User,
                token: token.to_owned(),
            },
            name: None,
            picture: None,
        }])));
    Harness {
        rt,
        _tokio: runtime,
    }
}

fn connect(h: &mut Harness) {
    h.change(|state| {
        let mut properties = state.properties.clone();
        properties.client_build_number = 777_777;
        state.receive(Inbox::Properties(Box::new(properties)));
    });
    h.frames_until(connected);
    assert_eq!(identified_build(h.state()), 777_777);
}

fn close(mut h: Harness) {
    h.change(|state| {
        state.settings.landing = Landing::LastPlace;
        state.quit();
    });
}

const SAVED: &str = "MTAwMA.saved";

#[test]
fn offline_restart_can_read_chats_and_dms_but_never_prefetches_or_sends() {
    let dir = tempfile::tempdir().unwrap();
    close(populated(&dir));
    let path = dir.path().join("cache/1000/history.json");
    let original = std::fs::read(&path).unwrap();
    let mut h = offline(&dir, SAVED);
    h.frames_until(|rt| rt.find("msg-3203").is_some());
    assert!(h.rt.find("connection-banner").is_some());
    h.click("channel-2101");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("channel-2103");
    assert!(h.rt.find("not-cached").is_some());
    h.click("home");
    assert!(h.rt.find("conversations-loading").is_none());
    assert!(h.rt.find("friends-loading").is_none());
    h.click("channel-5000");
    assert!(h.rt.elements().iter().any(|item| {
        item.key
            .as_deref()
            .is_some_and(|key| key.starts_with("msg-"))
    }));
    h.click("guild-2000");
    h.click("channel-2101");
    h.change(|s| {
        s.composer_field().insert("waiting for Wi-Fi");
        s.send();
    });
    assert_eq!(
        h.state().client().unwrap().composer.text,
        "waiting for Wi-Fi"
    );
    let fake = h.state().backend.replay.as_ref().unwrap();
    assert_eq!(fake.connections(), 0);
    assert!(fake.requests().is_empty());
    close(h);
    assert!(std::fs::read(&path).unwrap() == original);

    let mut again = offline(&dir, SAVED);
    again.frames_until(|rt| rt.find("msg-3005").is_some());
    again.frames_until(|rt| rt.state.client().unwrap().composer.text == "waiting for Wi-Fi");
    connect(&mut again);
    again.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .snapshot
            .channel
            .as_ref()
            .is_some_and(|view| view.history_loaded)
    });
    assert!(again.rt.find("msg-3005").is_some());
    assert_eq!(
        again.state().client().unwrap().composer.text,
        "waiting for Wi-Fi"
    );
    let path = "/channels/2101/messages?limit=50";
    assert_eq!(posted(&again.rt, "GET", path).len(), 1);
    assert!(posted(&again.rt, "GET", "/channels/2103/messages?limit=50").is_empty());
    assert!(posted(&again.rt, "POST", "/channels/2101/messages").is_empty());
}

#[test]
fn cached_data_is_private_to_saved_accounts_and_erased_on_logout() {
    let dir = tempfile::tempdir().unwrap();
    close(populated(&dir));
    let file = dir.path().join("cache/1000/history.json");
    assert!(file.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o077,
            0
        );
    }
    let mut other = offline(&dir, "OTk5.saved");
    other.frames_until(|rt| rt.state.opening.is_none());
    assert!(other.state().client().is_none());
    assert!(other.rt.find("guild-2000").is_none());
    drop(other);
    let mut h = offline(&dir, SAVED);
    h.frames_until(|rt| rt.find("msg-3203").is_some());
    h.change(State::logout);
    close(h);
    assert!(!file.exists());
    assert!(!file.with_file_name("reading.json").exists());
}

#[test]
fn corrupt_history_does_not_block_an_online_login() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("cache/1000/history.json");
    crate::private_file::write(&file, b"{").unwrap();
    let mut h = offline(&dir, SAVED);
    h.frames_until(|rt| rt.state.opening.is_none());
    assert!(h.state().client().is_none());
    connect(&mut h);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    close(h);
    let bytes = std::fs::read(file).unwrap();
    assert!(
        !bytes
            .windows(SAVED.len())
            .any(|part| part == SAVED.as_bytes())
    );
    assert!(Cache::from_offline(&bytes, discidium_core::model::UserId::new(1000)).is_some());
}

#[test]
fn the_reading_position_survives_an_offline_restart() {
    let dir = tempfile::tempdir().unwrap();
    let h = reading::scroll_back(49, 980.0, Some(dir.path().to_owned()));
    let rows = reading::visible(&h);
    close(h);
    let mut h = offline(&dir, SAVED);
    h.frames_until(|rt| rt.find(&rows[0].0).is_some());
    h.rt.frame(0.5);
    reading::check(&h, &rows[0]);
}

#[test]
fn a_warmed_chat_and_its_emoji_are_available_with_network_images_disabled() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::build_with(
        Recording::demo(),
        None,
        Some(dir.path().to_owned()),
        crate::settings::Store::default(),
        Pictures::MadeUp,
    );
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        json!({
            "id":"3960","channel_id":"2102","content":"<:wave:501>","timestamp":"",
            "author":{"id":"1001","username":"ada"}
        }),
    );
    let help = ChannelId::new(2102);
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .session
            .cache()
            .messages(help)
            .is_some_and(|messages| messages.get(MessageId::new(3960)).is_some())
    });
    h.point_at("channel-2102");
    let url = crate::markdown::Emoji::url_for(501, false);
    h.frames_until(|rt| {
        rt.state
            .images
            .get(&url)
            .is_some_and(rune::image::Image::is_ready)
    });
    assert_eq!(
        h.state().client().unwrap().channel,
        Some(ChannelId::new(2101))
    );
    close(h);
    let mut h = offline(&dir, SAVED);
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("channel-2102");
    assert!(h.rt.find("msg-3203").is_some());
    assert!(h.rt.find("msg-3960").is_some());
    h.frames_until(|rt| {
        rt.state
            .images
            .get(&url)
            .is_some_and(rune::image::Image::is_ready)
    });
    assert!(
        h.state()
            .backend
            .replay
            .as_ref()
            .unwrap()
            .requests()
            .is_empty()
    );
    h.change(State::logout);
    close(h);
    assert!(!dir.path().join("cache/1000/images").exists());
}

#[test]
fn offline_pins_do_not_disappear_on_a_failed_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = populated(&dir);
    h.click("channel-2101");
    h.click("pins-button");
    h.frames_until(|rt| rt.find("pin-3003").is_some());
    close(h);

    let path = "/channels/2101/messages/pins?limit=50";
    let mut recording = Recording::demo();
    recording.entries.retain(
        |entry| !matches!(entry, discidium_replay::Entry::Http {path: url, ..} if url == path),
    );
    let mut h = offline_with(&dir, SAVED, recording);
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("pins-button");
    assert!(h.rt.find("pin-3003").is_some());
    let fake = h.state().backend.replay.as_ref().unwrap();
    assert!(fake.requests().is_empty());
    fake.respond("GET", path, 503, json!({"message": "Unavailable"}));
    connect(&mut h);
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("pinned messages"))
    });
    assert!(h.rt.find("pin-3003").is_some());
    assert!(h.rt.find("retry-pins").is_some());
}

fn fresh_ready() -> Recording {
    let mut recording = Recording::demo();
    for entry in &mut recording.entries {
        if let discidium_replay::Entry::GatewayReceived { payload } = entry
            && payload["t"] == "READY"
        {
            let data = &mut payload["d"];
            data["private_channels"][1]["last_message_id"] = json!("5500");
            let help = data["guilds"][0]["channels"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|channel| channel["id"] == "2102")
                .unwrap();
            help["last_message_id"] = json!("3203");
            data["read_state"]["entries"] = json!([
                {"id":"2101","last_message_id":"3001","mention_count":1},
                {"id":"2102","last_message_id":"3201","mention_count":0}
            ]);
        }
    }
    recording
}

#[test]
fn first_live_connection_checks_mentions_and_latest_dm_again() {
    let dir = tempfile::tempdir().unwrap();
    close(populated(&dir));
    let mut h = offline_with(&dir, SAVED, fresh_ready());
    h.rt.state.settings.landing = Landing::LatestConversation;
    h.frames_until(|rt| {
        rt.state
            .client()
            .is_some_and(|client| client.channel == Some(ChannelId::new(5000)))
    });
    connect(&mut h);
    assert_eq!(
        h.state().client().unwrap().channel,
        Some(ChannelId::new(5100))
    );
    assert!(posted(&h.rt, "GET", "/channels/5000/messages?limit=50").is_empty());
    drop(h);

    let mut h = offline_with(&dir, SAVED, fresh_ready());
    h.rt.state.settings.mentions_first = true;
    h.frames_until(|rt| rt.find("msg-3203").is_some());
    connect(&mut h);
    let client = h.state().client().unwrap();
    assert_eq!(client.channel, Some(ChannelId::new(2101)));
    assert_eq!(client.unread_from, Some(MessageId::new(3001)));
}

#[test]
fn first_live_connection_updates_the_read_boundary_without_stealing_navigation() {
    let dir = tempfile::tempdir().unwrap();
    close(populated(&dir));
    let mut h = offline_with(&dir, SAVED, fresh_ready());
    h.frames_until(|rt| rt.find("msg-3203").is_some());
    connect(&mut h);
    assert_eq!(
        h.state().client().unwrap().unread_from,
        Some(MessageId::new(3201))
    );
    drop(h);

    let mut h = offline_with(&dir, SAVED, fresh_ready());
    h.rt.state.settings.mentions_first = true;
    h.frames_until(|rt| rt.find("msg-3203").is_some());
    h.click("home");
    h.click("channel-5000");
    connect(&mut h);
    assert_eq!(
        h.state().client().unwrap().channel,
        Some(ChannelId::new(5000))
    );
    assert!(posted(&h.rt, "GET", "/channels/2101/messages?limit=50").is_empty());
}

#[test]
fn an_empty_loaded_chat_is_available_offline() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = populated(&dir);
    h.state().backend.replay.as_ref().unwrap().respond(
        "GET",
        "/channels/2103/messages?limit=50",
        200,
        json!([]),
    );
    h.click("channel-2103");
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .snapshot
            .channel
            .as_ref()
            .is_some_and(|view| view.id == ChannelId::new(2103) && view.history_loaded)
    });
    close(h);
    let mut h = offline(&dir, SAVED);
    h.frames_until(|rt| {
        rt.state
            .client()
            .is_some_and(|client| client.channel == Some(ChannelId::new(2103)))
    });
    assert!(h.rt.find("not-cached").is_none());
    assert!(h.rt.find("conversation").is_some());
}

#[test]
fn typing_does_not_rewrite_saved_history() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::build_in(Recording::demo(), None, Some(dir.path().to_owned()));
    h.frames_until(connected);
    h.frames_until(|rt| {
        !rt.state
            .client()
            .unwrap()
            .session
            .cache()
            .member_rows(GuildId::new(2000))
            .is_empty()
    });
    let flush = |state: &State| {
        state.save_cached();
        state.stores.offline.as_ref().unwrap().finish();
    };
    flush(h.state());
    let path = dir.path().join("cache/1000/history.json");
    std::fs::remove_file(&path).unwrap();
    let now = Instant::now();
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "TYPING_START",
        json!({"channel_id":"2102","user_id":"1001","timestamp":1}),
    );
    h.frames_until(|rt| {
        !rt.state
            .client()
            .unwrap()
            .session
            .cache()
            .typing(ChannelId::new(2102), now)
            .is_empty()
    });
    flush(h.state());
    assert!(!path.exists());

    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        json!({"id":"3960","channel_id":"2102","content":"new","timestamp":"",
        "author":{"id":"1001","username":"ada"}}),
    );
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .session
            .cache()
            .messages(ChannelId::new(2102))
            .is_some_and(|history| history.get(MessageId::new(3960)).is_some())
    });
    flush(h.state());
    assert!(path.exists());
}

#[test]
fn notes_stay_read_only_offline_until_the_profile_reconnects() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = populated(&dir);
    let ada = discidium_core::model::UserId::new(1001);
    let path = "/users/@me/notes/1001";
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "USER_NOTE_UPDATE",
        json!({"id": ada, "note": "met at a talk"}),
    );
    h.frames_until(|rt| {
        rt.state.client().unwrap().session.cache().note(ada) == Some("met at a talk")
    });
    close(h);

    let mut h = offline(&dir, SAVED);
    h.frames_until(|rt| rt.find("msg-3203").is_some());
    connect(&mut h);
    assert!(posted(&h.rt, "GET", path).is_empty());
    close(h);

    let mut h = offline(&dir, SAVED);
    h.frames_until(|rt| rt.find("msg-3203").is_some());
    h.change(|state| state.open_profile(ada, Spot::default().into()));
    h.frames_until(|rt| rt.find("profile-note").is_some());
    assert!(h.rt.find("note-field").is_none());
    assert_eq!(
        h.state().client().unwrap().note.as_ref().unwrap().text.text,
        "met at a talk"
    );
    assert!(posted(&h.rt, "GET", path).is_empty());
    h.state().backend.replay.as_ref().unwrap().respond(
        "GET",
        path,
        200,
        json!({"note": "likes tea"}),
    );
    connect(&mut h);
    h.frames_until(|rt| {
        rt.find("note-field").is_some()
            && rt.state.client().unwrap().note.as_ref().unwrap().text.text == "likes tea"
    });
    h.change(State::close_profile);
    assert_eq!(posted(&h.rt, "GET", path).len(), 1);
    assert!(posted(&h.rt, "PUT", path).is_empty());
}

#[test]
fn a_fresh_mention_does_not_interrupt_scrolling_saved_messages() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = reading::scroll_back(49, 980.0, Some(dir.path().to_owned()));
    h.click("scroll-bottom");
    h.frames_until(|rt| rt.state.client().unwrap().at_bottom);
    close(h);
    let mut h = offline_with(&dir, SAVED, fresh_ready());
    h.rt.state.settings.mentions_first = true;
    h.frames_until(|rt| rt.find("msg-4048").is_some());
    h.rt.frame(0.5);
    let (x, y) = h.place("conversation");
    h.rt.wheel(x, y, 980.0);
    h.frames_until(|rt| !rt.state.client().unwrap().at_bottom);
    connect(&mut h);
    assert_eq!(
        h.state().client().unwrap().channel,
        Some(ChannelId::new(2103))
    );
    assert!(posted(&h.rt, "GET", "/channels/2101/messages?limit=50").is_empty());
}
