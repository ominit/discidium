use discidium_replay::Recording;
use rune::{App, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

use super::*;

struct Harness {
    rt: Runtime<State>,
    _tokio: tokio::runtime::Runtime,
}

impl Harness {
    fn demo() -> Self {
        Self::with(Recording::demo())
    }

    fn with(recording: Recording) -> Self {
        Self::build(recording, None)
    }

    fn with_web_app(page: &str) -> Self {
        Self::build(Recording::demo(), Some(page))
    }

    fn build(recording: Recording, web_app: Option<&str>) -> Self {
        let tokio = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let handle = tokio.handle().clone();
        let replay = tokio.block_on(FakeDiscord::start(&recording)).unwrap();
        replay.respond("GET", "/web-app", 200, json!({"BUILD_NUMBER": "777777"}));
        let web_app = web_app.map(|page| format!("{}{page}", replay.api_url()));
        let rt = App::new(crate::spec())
            .init(move || {
                State::new(Backend {
                    runtime: handle,
                    wake: Arc::new(|| {}),
                    keychain: false,
                    notifications: false,
                    activity: crate::activity::Activity::default(),
                    fetch_images: false,
                    settings: crate::settings::Store::default(),
                    cookies: None,
                    replay: Some(replay),
                    recorder: None,
                    web_app,
                })
            })
            .headless_runtime((1200.0, 760.0), Env::new(true, 1.0));
        Self { rt, _tokio: tokio }
    }

    fn frames_until(&mut self, mut done: impl FnMut(&mut Runtime<State>) -> bool) {
        for _ in 0..500 {
            self.rt.frame(1.0 / 60.0);
            if done(&mut self.rt) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the UI never reached the expected state");
    }

    fn click(&mut self, key: &str) {
        self.rt.frame(0.5);
        let (x, y) = self
            .rt
            .find(key)
            .unwrap_or_else(|| panic!("no element keyed {key}"));
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.rt.frame(0.0);
    }

    fn right_click(&mut self, key: &str) {
        self.rt.frame(0.5);
        let (x, y) = self
            .rt
            .find(key)
            .unwrap_or_else(|| panic!("no element keyed {key}"));
        self.rt.secondary_down(x, y);
        self.rt.secondary_up(x, y);
        self.rt.frame(0.0);
    }

    fn texts(&self) -> Vec<String> {
        self.rt
            .elements()
            .into_iter()
            .filter_map(|element| element.text)
            .collect()
    }
}

fn connected(rt: &mut Runtime<State>) -> bool {
    rt.state
        .client()
        .is_some_and(|client| client.snapshot.me.is_some())
}

fn identified_build(state: &State) -> serde_json::Value {
    state
        .backend
        .replay
        .as_ref()
        .unwrap()
        .sent()
        .into_iter()
        .find(|payload| payload["op"] == 2)
        .unwrap()["d"]["properties"]["client_build_number"]
        .clone()
}

#[test]
fn sessions_wait_for_the_current_build_number() {
    let mut h = Harness::with_web_app("/web-app");
    assert!(matches!(h.rt.state.screen, Screen::Starting));
    h.frames_until(connected);
    assert_eq!(identified_build(&h.rt.state), 777_777);
}

#[test]
fn sessions_start_when_the_build_number_is_unavailable() {
    let mut h = Harness::with_web_app("/missing");
    h.frames_until(connected);
    assert_eq!(
        identified_build(&h.rt.state),
        ClientProperties::detect().client_build_number
    );
}

#[test]
fn opens_a_guild_and_reads_its_history() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    assert!(h.rt.find("guild-2000").is_some());
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    let texts = h.texts();
    assert!(
        texts.iter().any(|text| text.contains("borrow checker")),
        "{texts:?}"
    );
    assert!(texts.iter().any(|text| text == "#general"));
}

#[test]
fn a_new_session_reloads_the_open_channel() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    let subscriptions = |state: &State| {
        let sent = state.backend.replay.as_ref().unwrap().sent();
        sent.iter().filter(|payload| payload["op"] == 37).count()
    };
    let before = subscriptions(&h.rt.state);
    let recording = Recording::demo();
    let ready = recording
        .dispatches()
        .find(|dispatch| dispatch["t"] == "READY")
        .unwrap();
    let replay = h.rt.state.backend.replay.as_ref().unwrap();
    replay.dispatch("READY", ready["d"].clone());
    h.frames_until(|rt| subscriptions(&rt.state) > before);
    h.frames_until(|rt| rt.find("msg-3005").is_some());
}

#[test]
fn sends_a_message_from_the_composer() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("composer");
    h.rt.key(KeyEvent {
        key: Key::Text("hello from the test".into()),
        mods: Mods::default(),
    });
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.frames_until(|rt| {
        rt.state.client().is_some_and(|client| {
            client.snapshot.channel.as_ref().is_some_and(|channel| {
                channel.messages.iter().any(|message| {
                    message.content == "hello from the test"
                        && message.delivery == crate::snapshot::Delivery::Sent
                })
            })
        })
    });
    assert!(h.rt.state.client().unwrap().composer.text.is_empty());
}

#[test]
fn opens_direct_messages_from_home() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.frames_until(|rt| rt.find("channel-5000").is_some());
    h.click("channel-5000");
    h.frames_until(|rt| rt.find("msg-5003").is_some());
    assert!(h.texts().iter().any(|text| text == "Ada"));
}

#[test]
fn the_plugins_panel_toggles_plugins() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("open-plugins");
    assert!(!h.rt.state.silent_typing.is_enabled());
    assert!(!h.rt.state.platform_indicators);
    h.click("silent-typing");
    assert!(h.rt.state.silent_typing.is_enabled());

    assert!(h.rt.find("idle-timeout").is_none());
    h.click("dnd-idle");
    assert!(h.rt.state.dnd_idle.settings().enabled);
    h.click("idle-timeout");
    assert_eq!(
        h.rt.state.dnd_idle.settings().idle_after,
        Duration::from_mins(15)
    );
    h.click("idle-pushes");
    assert!(!h.rt.state.dnd_idle.settings().push_while_idle);

    h.click("platform-indicators");
    assert!(h.rt.state.platform_indicators);
    h.click("close-settings");
    assert!(h.rt.find("settings").is_none());
}

#[test]
fn dnd_idle_sets_do_not_disturb_once_connected() {
    let mut h = Harness::demo();
    h.frames_until(|rt| {
        rt.state
            .client()
            .is_some_and(|client| client.connection == ConnectionState::Connected)
    });
    h.rt.state
        .dnd_idle
        .update_settings(|settings| settings.enabled = true);
    h.frames_until(|rt| {
        rt.state.backend.replay.as_ref().is_some_and(|fake| {
            fake.sent()
                .iter()
                .any(|payload| payload["op"] == 3 && payload["d"]["status"] == "dnd")
        })
    });
}

#[test]
fn login_needs_a_token() {
    let tokio = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let handle = tokio.handle().clone();
    let mut rt = App::new(crate::spec())
        .init(move || {
            State::new(Backend {
                runtime: handle,
                wake: Arc::new(|| {}),
                keychain: false,
                notifications: false,
                activity: crate::activity::Activity::default(),
                fetch_images: false,
                settings: crate::settings::Store::default(),
                cookies: None,
                replay: None,
                recorder: None,
                web_app: None,
            })
        })
        .headless_runtime((1200.0, 760.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (x, y) = rt.find("login").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.find("login-error").is_some());
}

#[test]
fn mentions_light_up_until_the_channel_is_opened() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let fake = h.rt.state.backend.replay.as_ref().unwrap();
    fake.dispatch(
        "MESSAGE_CREATE",
        serde_json::json!({
            "id": "3100", "channel_id": "2102", "content": "help <@1000>", "timestamp": "",
            "author": {"id": "1001", "username": "ada"},
            "mentions": [{"id": "1000", "username": "you"}],
        }),
    );
    let guild_mentions = |rt: &Runtime<State>| {
        rt.state.client().map_or(0, |client| {
            client
                .snapshot
                .guilds()
                .find(|guild| guild.id == GuildId::new(2000))
                .map_or(0, |guild| guild.mentions)
        })
    };
    h.frames_until(|rt| guild_mentions(rt) == 1);
    assert_eq!(h.rt.state.title, "(1) Discidium");
    h.click("guild-2000");
    let help = |rt: &Runtime<State>| {
        rt.state.client().and_then(|client| {
            client
                .snapshot
                .channels
                .iter()
                .find(|item| item.id == ChannelId::new(2102))
                .cloned()
        })
    };
    assert!(help(&h.rt).is_some_and(|item| item.unread && item.mentions == 1));
    h.click("channel-2102");
    h.frames_until(|rt| guild_mentions(rt) == 0);
    assert!(help(&h.rt).is_some_and(|item| !item.unread));
}

#[test]
fn right_click_opens_message_actions() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3002").is_some());

    h.right_click("msg-3005");
    assert!(h.rt.find("reply-3005").is_some());
    assert!(
        h.rt.find("edit-3005").is_none(),
        "only your own messages can be edited"
    );
    h.click("reply-3005");
    assert!(h.rt.find("draft-bar").is_some());
    h.click("cancel-draft");
    assert!(h.rt.find("draft-bar").is_none());

    h.right_click("msg-3002");
    h.click("edit-3002");
    assert_eq!(
        h.rt.state.client().unwrap().composer.text,
        "Did the parser rewrite land?"
    );
    h.rt.key(KeyEvent {
        key: Key::Text(" Yes.".into()),
        mods: Mods::default(),
    });
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.frames_until(|rt| {
        rt.state
            .client()
            .and_then(|client| client.message(discidium_core::model::MessageId::new(3002)))
            .is_some_and(|message| message.edited && message.raw.ends_with("Yes."))
    });

    h.right_click("msg-3002");
    h.click("delete-3002");
    assert!(h.rt.find("msg-3002").is_some());
    h.click("delete-3002");
    h.frames_until(|rt| rt.find("msg-3002").is_none());
}

#[test]
fn shares_the_running_game_until_turned_off() {
    let exe = std::env::current_exe().unwrap();
    let name = exe.file_name().unwrap().to_string_lossy().into_owned();
    let executables: Vec<serde_json::Value> = ["linux", "darwin", "win32"]
        .iter()
        .map(|os| serde_json::json!({"name": name, "os": os}))
        .collect();
    let mut recording = Recording::demo();
    recording.entries.push(discidium_replay::Entry::Http {
        method: "GET".to_owned(),
        path: "/applications/detectable".to_owned(),
        request: None,
        status: 200,
        response: serde_json::json!([{
            "id": "77", "name": "Test Game",
            "executables": executables,
        }]),
    });
    let mut h = Harness::with(recording);
    let playing = |rt: &Runtime<State>, wanted: bool| {
        rt.state.backend.replay.as_ref().is_some_and(|fake| {
            fake.sent()
                .iter()
                .rev()
                .find(|payload| payload["op"] == 3)
                .is_some_and(|presence| {
                    let shared = presence["d"]["activities"]
                        .as_array()
                        .is_some_and(|activities| {
                            activities
                                .iter()
                                .any(|activity| activity["name"] == "Test Game")
                        });
                    shared == wanted
                })
        })
    };
    let wait = |h: &mut Harness, wanted: bool| {
        for _ in 0..500 {
            h.rt.frame(1.0 / 60.0);
            if playing(&h.rt, wanted) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let presences: Vec<serde_json::Value> =
            h.rt.state
                .backend
                .replay
                .as_ref()
                .map(|fake| {
                    fake.sent()
                        .into_iter()
                        .filter(|payload| payload["op"] == 3)
                        .map(|payload| payload["d"]["activities"].clone())
                        .collect()
                })
                .unwrap_or_default();
        panic!(
            "sharing never became {wanted}: playing {:?}, sharing {}, connection {:?}, presences {presences:?}",
            h.rt.state.games.playing(),
            h.rt.state.games.sharing,
            h.rt.state.client().map(|client| client.connection.clone()),
        );
    };
    wait(&mut h, true);
    assert_eq!(h.rt.state.games.playing(), Some("Test Game"));
    h.click("game-activity");
    wait(&mut h, false);
}

#[test]
fn plugin_settings_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let tokio = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let start = || {
        State::new(Backend {
            runtime: tokio.handle().clone(),
            wake: Arc::new(|| {}),
            keychain: false,
            notifications: false,
            activity: crate::activity::Activity::default(),
            fetch_images: false,
            settings: crate::settings::Store::at(path.clone()),
            cookies: None,
            replay: None,
            recorder: None,
            web_app: None,
        })
    };
    let mut first = start();
    first.toggle_silent_typing();
    first.toggle_dnd_idle();
    first.cycle_idle_timeout();
    first.toggle_game_activity();
    let second = start();
    assert!(second.silent_typing.is_enabled());
    let dnd = second.dnd_idle.settings();
    assert!(dnd.enabled);
    assert_eq!(dnd.idle_after, Duration::from_mins(15));
    assert!(!second.games.sharing);
}

#[test]
fn escape_cancels_a_reply() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.right_click("msg-3005");
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    assert!(h.rt.find("reply-3005").is_none());

    h.right_click("msg-3005");
    h.click("reply-3005");
    h.click("composer");
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    assert!(
        h.rt.find("draft-bar").is_none(),
        "escape in the composer cancels the reply"
    );
}

#[test]
fn the_status_picker_updates_presence() {
    let mut h = Harness::demo();
    h.frames_until(|rt| {
        rt.state
            .client()
            .is_some_and(|client| client.connection == ConnectionState::Connected)
    });
    h.click("status-picker");
    h.click("status-Idle");
    assert!(h.rt.find("status-menu").is_none());
    h.frames_until(|rt| {
        rt.state.backend.replay.as_ref().is_some_and(|fake| {
            fake.sent()
                .iter()
                .any(|payload| payload["op"] == 3 && payload["d"]["status"] == "idle")
        })
    });
}

#[test]
fn the_switcher_jumps_to_a_channel() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.rt.key(KeyEvent {
        key: Key::Command('k'),
        mods: Mods {
            cmd: true,
            ctrl: true,
            ..Mods::default()
        },
    });
    h.rt.frame(0.0);
    assert!(h.rt.find("switcher-input").is_some());
    h.rt.key(KeyEvent {
        key: Key::Text("help".into()),
        mods: Mods::default(),
    });
    h.rt.frame(1.0 / 60.0);
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.frames_until(|rt| {
        rt.state.client().is_some_and(|client| {
            client.channel == Some(ChannelId::new(2102)) && client.switcher.is_none()
        })
    });
    h.frames_until(|rt| rt.find("msg-3203").is_some());
}

#[test]
fn clicking_a_reaction_toggles_yours() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("reaction-3005-0").is_some());
    let reactions = |rt: &Runtime<State>| -> Vec<(String, u32, bool)> {
        rt.state
            .client()
            .and_then(|client| client.message(discidium_core::model::MessageId::new(3005)))
            .map(|message| {
                message
                    .reactions
                    .iter()
                    .map(|reaction| (reaction.label.clone(), reaction.count, reaction.me))
                    .collect()
            })
            .unwrap_or_default()
    };
    assert_eq!(
        reactions(&h.rt),
        [("🚀".to_owned(), 2, false), ("😂".to_owned(), 1, true)]
    );
    h.click("reaction-3005-0");
    h.frames_until(|rt| reactions(rt).first() == Some(&("🚀".to_owned(), 3, true)));
    h.click("reaction-3005-1");
    h.frames_until(|rt| reactions(rt).len() == 1);
}

#[test]
fn up_in_an_empty_composer_edits_your_last_message() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3002").is_some());
    h.click("composer");
    h.rt.key(KeyEvent {
        key: Key::Up,
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    let client = h.rt.state.client().unwrap();
    assert_eq!(
        client.draft,
        Draft::Edit {
            id: discidium_core::model::MessageId::new(3002)
        }
    );
    assert_eq!(client.composer.text, "Did the parser rewrite land?");
}

#[test]
fn failed_messages_can_be_retried_or_discarded() {
    let mut recording = Recording::demo();
    recording.entries.push(discidium_replay::Entry::Http {
        method: "POST".to_owned(),
        path: "/channels/2101/messages".to_owned(),
        request: None,
        status: 500,
        response: serde_json::json!({"message": "try again", "code": 0}),
    });
    recording.entries.push(discidium_replay::Entry::Http {
        method: "POST".to_owned(),
        path: "/channels/2101/messages".to_owned(),
        request: None,
        status: 200,
        response: serde_json::json!({
            "id": "9999", "channel_id": "2101", "content": "flaky",
            "author": {"id": "1000", "username": "you", "global_name": "You"},
            "timestamp": "2026-12-01T00:00:00.000000+00:00",
        }),
    });
    let mut h = Harness::with(recording);
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("composer");
    h.rt.key(KeyEvent {
        key: Key::Text("flaky".into()),
        mods: Mods::default(),
    });
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    let failed = |rt: &Runtime<State>| {
        rt.state.client().and_then(|client| {
            client
                .snapshot
                .channel
                .as_ref()?
                .messages
                .iter()
                .find_map(|message| {
                    matches!(message.delivery, crate::snapshot::Delivery::Failed(_))
                        .then_some(message.id)
                })
        })
    };
    h.frames_until(|rt| failed(rt).is_some());
    let id = failed(&h.rt).unwrap();
    h.click(&format!("retry-{id}"));
    h.frames_until(|rt| {
        rt.state.client().is_some_and(|client| {
            client.snapshot.channel.as_ref().is_some_and(|channel| {
                channel.messages.iter().any(|message| {
                    message.raw == "flaky" && message.delivery == crate::snapshot::Delivery::Sent
                })
            })
        })
    });
    assert!(failed(&h.rt).is_none());
}

#[test]
fn message_opens_a_direct_conversation() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3003").is_some());
    h.right_click("msg-3003");
    h.click("dm-3003");
    h.frames_until(|rt| {
        rt.state.client().is_some_and(|client| {
            client.channel == Some(ChannelId::new(5000)) && client.snapshot.home_selected
        })
    });
}

#[test]
fn dropping_a_file_uploads_it() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("diagram.txt");
    std::fs::write(&path, "boxes and arrows").unwrap();
    let at = h.rt.find("messages");
    h.rt.drop_files(vec![path], at);
    h.rt.frame(0.0);
    h.frames_until(|rt| {
        rt.state.client().is_some_and(|client| {
            client.snapshot.channel.as_ref().is_some_and(|channel| {
                channel.messages.iter().any(|message| {
                    message
                        .attachments
                        .iter()
                        .any(|file| file.name == "diagram.txt")
                })
            })
        })
    });
}

#[test]
fn guild_channels_show_the_member_list() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    assert!(
        h.rt.find("members").is_none(),
        "direct messages have no member list"
    );
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("member-1001").is_some());
    assert!(h.rt.find("group-offline").is_some());
    h.frames_until(|rt| {
        rt.state
            .backend
            .replay
            .as_ref()
            .unwrap()
            .sent()
            .iter()
            .any(|payload| {
                payload["op"] == 37
                    && payload["d"]["subscriptions"]["2000"]["channels"]["2101"].is_array()
            })
    });
}

#[test]
fn clicking_a_member_shows_their_profile() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("member-1001").is_some());
    h.click("member-1001");
    h.frames_until(|rt| rt.find("profile-message").is_some());
    let texts = h.texts();
    assert!(texts.iter().any(|text| text == "Maintainer"), "{texts:?}");
    h.click("profile-message");
    h.frames_until(|rt| {
        rt.state
            .client()
            .is_some_and(|client| client.channel == Some(ChannelId::new(5000)))
    });
}

#[test]
fn opens_a_thread_from_under_its_channel() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("channel-2110").is_some());
    h.click("channel-2110");
    h.frames_until(|rt| rt.find("msg-3102").is_some());
    let texts = h.texts();
    assert!(
        texts.iter().any(|text| text == "#general › parser rewrite"),
        "{texts:?}"
    );
}

#[test]
fn folders_open_to_show_their_servers() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    assert!(h.rt.find("folder-42").is_some());
    assert!(h.rt.find("guild-6000").is_none());
    h.click("folder-42");
    h.frames_until(|rt| rt.find("guild-6000").is_some());
    h.click("guild-6000");
    h.frames_until(|rt| rt.find("channel-6101").is_some());
    h.click("folder-42");
    h.frames_until(|rt| rt.find("guild-6000").is_none());
}

#[test]
fn opening_an_unread_channel_marks_where_new_messages_start() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    assert!(h.rt.find("new-3004").is_some());
}

#[test]
fn typing_at_suggests_people_and_sends_a_mention() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("composer");
    let press = |h: &mut Harness, key: Key| {
        h.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        h.rt.frame(0.0);
    };
    press(&mut h, Key::Text("ping @gr".into()));
    h.frames_until(|rt| rt.find("completion-0").is_some());
    press(&mut h, Key::Tab);
    assert!(h.rt.find("completion").is_none());
    press(&mut h, Key::Text("now".into()));
    press(&mut h, Key::Enter);
    h.frames_until(|rt| {
        rt.state
            .backend
            .replay
            .as_ref()
            .unwrap()
            .requests()
            .iter()
            .any(|request| {
                request.method == "POST"
                    && request.path == "/channels/2101/messages"
                    && request
                        .body
                        .as_ref()
                        .is_some_and(|body| body["content"] == "ping <@1002> now")
            })
    });
}

#[test]
fn accepting_a_friend_request_moves_it_to_friends() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.frames_until(|rt| rt.find("friend-1001").is_some());
    assert!(h.rt.find("friend-1003").is_none());
    h.click("friends-pending");
    h.frames_until(|rt| rt.find("accept-1003").is_some());
    h.click("accept-1003");
    h.frames_until(|rt| rt.find("friend-1003").is_none());
    h.click("friends-all");
    h.frames_until(|rt| rt.find("message-1003").is_some());
    h.click("friends-pending");
    h.frames_until(|rt| rt.find("cancel-1005").is_some());
    h.click("cancel-1005");
    h.frames_until(|rt| rt.find("friend-1005").is_none());
}

#[test]
fn reacting_from_the_picker_adds_a_reaction() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3004").is_some());
    h.right_click("msg-3004");
    h.click("react-3004");
    h.frames_until(|rt| rt.find("pick-3004-11").is_some());
    h.click("pick-3004-0");
    assert!(h.rt.find("picker-3004").is_none());
    h.frames_until(|rt| rt.find("reaction-3004-0").is_some());
    let reactions = &h
        .rt
        .state
        .client()
        .unwrap()
        .message(MessageId::new(3004))
        .unwrap()
        .reactions;
    assert_eq!(reactions.len(), 1);
    assert!(
        reactions
            .first()
            .is_some_and(|reaction| reaction.me && reaction.label == "👍")
    );
}

#[test]
fn clicking_an_author_opens_and_escape_closes_the_profile() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("author-3004").is_some());
    h.click("author-3004");
    h.frames_until(|rt| rt.find("profile").is_some());
    assert!(h.rt.find("member-1001").is_none());
    h.click("composer");
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    assert!(h.rt.find("profile").is_none());
    assert!(h.rt.find("member-1001").is_some());
}

#[test]
fn right_click_marks_read_and_mutes() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let guild_unread = |rt: &Runtime<State>| {
        rt.state.client().is_some_and(|client| {
            client
                .snapshot
                .guilds()
                .any(|guild| guild.id == GuildId::new(2000) && guild.unread)
        })
    };
    assert!(guild_unread(&h.rt));
    h.right_click("guild-2000");
    h.click("context-read");
    assert!(h.rt.find("context-menu").is_none());
    assert!(!guild_unread(&h.rt));
    h.frames_until(|rt| {
        rt.state
            .backend
            .replay
            .as_ref()
            .unwrap()
            .requests()
            .iter()
            .any(|request| {
                request.path == "/read-states/ack-bulk"
                    && request
                        .body
                        .as_ref()
                        .is_some_and(|body| body["read_states"][0]["channel_id"] == "2101")
            })
    });

    h.click("guild-2000");
    h.frames_until(|rt| rt.find("channel-2102").is_some());
    h.right_click("channel-2102");
    h.click("context-mute");
    let muted = |rt: &Runtime<State>| {
        rt.state.client().is_some_and(|client| {
            client
                .snapshot
                .channels
                .iter()
                .any(|item| item.id == ChannelId::new(2102) && item.muted)
        })
    };
    assert!(muted(&h.rt));
    h.frames_until(|rt| {
        rt.state
            .backend
            .replay
            .as_ref()
            .unwrap()
            .requests()
            .iter()
            .any(|request| {
                request.path == "/users/@me/guilds/2000/settings"
                    && request
                        .body
                        .as_ref()
                        .is_some_and(|body| body["channel_overrides"]["2102"]["muted"] == true)
            })
    });
}

#[test]
fn clicking_elsewhere_closes_the_context_menu() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.rt.frame(0.5);
    h.right_click("guild-2000");
    assert!(h.rt.find("context-menu").is_some());
    h.rt.frame(0.5);
    h.rt.pointer_down(700.0, 400.0);
    h.rt.pointer_up(700.0, 400.0);
    h.rt.frame(0.0);
    assert!(h.rt.find("context-menu").is_none());
}

#[test]
fn clicking_a_reply_jumps_to_the_original() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    let fake = h.rt.state.backend.replay.as_ref().unwrap();
    fake.dispatch(
        "MESSAGE_CREATE",
        serde_json::json!({
            "id": "3100", "channel_id": "2101", "content": "agreed", "timestamp": "",
            "type": 19,
            "author": {"id": "1001", "username": "ada"},
            "referenced_message": {
                "id": "3001", "channel_id": "2101", "content": "Welcome", "timestamp": "",
                "author": {"id": "1004", "username": "helperbot"},
            },
        }),
    );
    h.frames_until(|rt| rt.find("reply-to-3100").is_some());
    h.click("reply-to-3100");
    h.frames_until(|rt| {
        rt.state
            .client()
            .is_some_and(|client| client.highlight == Some(MessageId::new(3001)))
    });

    fake_reply_to_missing(&mut h);
}

fn fake_reply_to_missing(h: &mut Harness) {
    let fake = h.rt.state.backend.replay.as_ref().unwrap();
    fake.dispatch(
        "MESSAGE_CREATE",
        serde_json::json!({
            "id": "3101", "channel_id": "2101", "content": "old news", "timestamp": "",
            "type": 19,
            "author": {"id": "1001", "username": "ada"},
            "referenced_message": {
                "id": "2999", "channel_id": "2101", "content": "ancient", "timestamp": "",
                "author": {"id": "1004", "username": "helperbot"},
            },
        }),
    );
    h.frames_until(|rt| rt.find("reply-to-3101").is_some());
    h.click("reply-to-3101");
    h.frames_until(|rt| {
        rt.state
            .client()
            .is_some_and(|client| client.notice.is_some())
    });
}

#[test]
fn pinned_messages_open_in_a_panel_and_jump() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("pins-button");
    h.frames_until(|rt| rt.find("pin-3003").is_some());
    assert!(h.rt.find("member-1001").is_none());
    h.click("pin-3003");
    h.frames_until(|rt| {
        rt.state
            .client()
            .is_some_and(|client| client.highlight == Some(MessageId::new(3003)))
    });
    h.click("pins-close");
    assert!(h.rt.find("pins").is_none());

    h.click("channel-2102");
    h.frames_until(|rt| rt.find("pins-button").is_some());
    h.click("pins-button");
    h.frames_until(|rt| {
        rt.elements().into_iter().any(|element| {
            element
                .text
                .is_some_and(|text| text.contains("doesn't have any pinned messages"))
        })
    });
}

#[test]
fn pasting_an_image_uploads_it() {
    const PIXEL: [u8; 67] = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("composer");
    h.rt.key(KeyEvent {
        key: Key::Text("look".into()),
        mods: Mods::default(),
    });
    let image = rune::ClipboardImage::from_png(PIXEL.to_vec()).unwrap();
    h.rt.paste_content(rune::ClipboardContent::new("").with_image(image));
    h.rt.frame(0.0);
    h.frames_until(|rt| {
        rt.state.client().is_some_and(|client| {
            client.snapshot.channel.as_ref().is_some_and(|channel| {
                channel.messages.iter().any(|message| {
                    message.content == "look"
                        && message
                            .attachments
                            .iter()
                            .any(|file| file.name == "image.png")
                })
            })
        })
    });
    assert!(h.rt.state.client().unwrap().composer.text.is_empty());
}

#[test]
fn searching_lists_matches_and_jumps_to_them() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("search");
    h.rt.key(KeyEvent {
        key: Key::Text("share".into()),
        mods: Mods::default(),
    });
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.frames_until(|rt| {
        rt.elements()
            .into_iter()
            .filter_map(|element| element.key)
            .any(|key| key.starts_with("search-hit-32"))
    });
    let hit =
        h.rt.elements()
            .into_iter()
            .filter_map(|element| element.key)
            .find(|key| key.starts_with("search-hit-32"))
            .unwrap();
    h.click(&hit);
    h.frames_until(|rt| {
        rt.state.client().is_some_and(|client| {
            client.channel == Some(ChannelId::new(2102)) && client.highlight.is_some()
        })
    });
    assert!(h.rt.find("search-panel").is_some());
}

#[test]
fn discord_message_links_open_in_the_app() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    assert!(
        h.rt.state
            .open_link(ChannelId::new(2102), Some(MessageId::new(3202)))
    );
    h.frames_until(|rt| {
        rt.state.client().is_some_and(|client| {
            client.channel == Some(ChannelId::new(2102))
                && client.highlight == Some(MessageId::new(3202))
        })
    });
    assert!(!h.rt.state.open_link(ChannelId::new(999), None));
    let link = &h
        .rt
        .state
        .client()
        .unwrap()
        .message(MessageId::new(3202))
        .unwrap()
        .link;
    assert_eq!(link, "https://discord.com/channels/2000/2102/3202");
}

#[test]
fn alt_arrows_move_between_channels_and_servers() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    let press = |h: &mut Harness, key: Key, mods: Mods| {
        h.rt.key(KeyEvent { key, mods });
        h.rt.frame(0.0);
    };
    let alt = Mods {
        alt: true,
        ..Mods::default()
    };
    let channel = |h: &Harness| h.rt.state.client().and_then(|client| client.channel);
    press(&mut h, Key::Down, alt);
    assert_eq!(channel(&h), Some(ChannelId::new(2110)));
    press(&mut h, Key::Down, alt);
    assert_eq!(channel(&h), Some(ChannelId::new(2102)));
    press(&mut h, Key::Up, alt);
    assert_eq!(channel(&h), Some(ChannelId::new(2110)));
    press(&mut h, Key::Down, Mods { ctrl: true, ..alt });
    assert_eq!(
        h.rt.state.client().map(|client| client.place),
        Some(Place::Guild(GuildId::new(4000)))
    );
    press(&mut h, Key::Up, Mods { ctrl: true, ..alt });
    press(&mut h, Key::Up, Mods { ctrl: true, ..alt });
    assert_eq!(
        h.rt.state.client().map(|client| client.place),
        Some(Place::Home)
    );
}

#[test]
fn clicking_an_image_opens_it_large() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    let fake = h.rt.state.backend.replay.as_ref().unwrap();
    fake.dispatch(
        "MESSAGE_CREATE",
        serde_json::json!({
            "id": "3150", "channel_id": "2101", "content": "", "timestamp": "",
            "author": {"id": "1001", "username": "ada"},
            "attachments": [{
                "id": "9", "filename": "flamegraph.png", "size": 1000,
                "url": "https://example.invalid/flamegraph.png",
                "content_type": "image/png", "width": 3200, "height": 1800,
            }],
        }),
    );
    h.frames_until(|rt| rt.find("file-3150-0").is_some());
    h.click("file-3150-0");
    h.frames_until(|rt| rt.find("lightbox").is_some());
    let lightbox = h.rt.state.client().unwrap().lightbox.clone().unwrap();
    assert_eq!((lightbox.image.width, lightbox.image.height), (960, 540));
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    assert!(h.rt.find("lightbox").is_none());
}

#[test]
fn marking_a_message_unread_holds_the_channel_unread() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3004").is_some());
    h.right_click("msg-3004");
    h.click("unread-3004");
    h.frames_until(|rt| rt.find("new-3004").is_some());
    for _ in 0..5 {
        h.rt.frame(0.1);
    }
    let unread =
        h.rt.state
            .client()
            .unwrap()
            .snapshot
            .channels
            .iter()
            .any(|item| item.id == ChannelId::new(2101) && item.unread);
    assert!(unread);
    assert!(
        h.rt.state
            .backend
            .replay
            .as_ref()
            .unwrap()
            .requests()
            .iter()
            .any(|request| { request.path == "/channels/2101/messages/3003/ack" })
    );
}

#[test]
fn leaving_a_server_needs_a_second_click() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.rt.frame(0.5);
    h.right_click("guild-2000");
    h.click("context-leave");
    assert!(h.rt.find("guild-2000").is_some());
    h.click("context-leave");
    h.frames_until(|rt| rt.find("guild-2000").is_none());
}

#[test]
fn forums_list_their_posts_and_open_them() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("channel-2104").is_some());
    h.click("channel-2104");
    h.frames_until(|rt| rt.find("post-2121").is_some());
    let order: Vec<String> =
        h.rt.elements()
            .into_iter()
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with("post-"))
            .collect();
    assert_eq!(order, ["post-2120", "post-2121"]);
    assert!(h.rt.find("composer").is_none());
    h.click("post-2120");
    h.frames_until(|rt| {
        rt.state
            .client()
            .is_some_and(|client| client.channel == Some(ChannelId::new(2120)))
    });
    h.frames_until(|rt| rt.find("join-thread").is_some());
}

#[test]
fn joining_by_invite_adds_the_server() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let guilds = |rt: &Runtime<State>| {
        rt.state
            .client()
            .map_or(0, |client| client.snapshot.guilds().count())
    };
    let before = guilds(&h.rt);
    h.click("add-server");
    h.frames_until(|rt| rt.find("join-dialog").is_some());
    h.click("join-field");
    h.rt.key(KeyEvent {
        key: Key::Text("not an invite".into()),
        mods: Mods::default(),
    });
    h.click("join-submit");
    assert!(h.rt.find("join-dialog").is_some());
    h.rt.state
        .join_field()
        .replace_text("https://discord.gg/rusty");
    h.click("join-submit");
    assert!(h.rt.find("join-dialog").is_none());
    h.frames_until(|rt| guilds(rt) == before + 1);
}

#[test]
fn setting_a_custom_status_saves_and_shares_it() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("status-picker");
    h.frames_until(|rt| rt.find("custom-status").is_some());
    h.rt.state
        .status_field()
        .replace_text("Writing a Discord client");
    h.click("custom-status");
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    assert_eq!(
        h.rt.state
            .client()
            .unwrap()
            .snapshot
            .custom_status
            .as_deref(),
        Some("Writing a Discord client")
    );
    h.frames_until(|rt| {
        let fake = rt.state.backend.replay.as_ref().unwrap();
        let saved = fake
            .requests()
            .iter()
            .any(|request| request.path == "/users/@me/settings-proto/1");
        let shared = fake.sent().iter().any(|payload| {
            payload["op"] == 3
                && payload["d"]["activities"]
                    .as_array()
                    .is_some_and(|activities| {
                        activities.iter().any(|activity| {
                            activity["type"] == 4 && activity["state"] == "Writing a Discord client"
                        })
                    })
        });
        saved && shared
    });
}

#[test]
fn replies_can_skip_pinging_the_author() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.right_click("msg-3005");
    h.click("reply-3005");
    h.click("reply-ping");
    h.click("composer");
    h.rt.key(KeyEvent {
        key: Key::Text("quietly".into()),
        mods: Mods::default(),
    });
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.frames_until(|rt| {
        rt.state
            .backend
            .replay
            .as_ref()
            .unwrap()
            .requests()
            .iter()
            .any(|request| {
                request.path == "/channels/2101/messages"
                    && request.body.as_ref().is_some_and(|body| {
                        body["content"] == "quietly"
                            && body["allowed_mentions"]["replied_user"] == false
                    })
            })
    });
}

#[test]
fn compact_mode_shows_a_name_on_every_message() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    let fake = h.rt.state.backend.replay.as_ref().unwrap();
    fake.dispatch(
        "MESSAGE_CREATE",
        serde_json::json!({
            "id": "3006", "channel_id": "2101", "content": "one more thing", "timestamp": "2026-11-30T18:04:30.000000+00:00",
            "author": {"id": "1002", "username": "grace", "global_name": "Grace"},
        }),
    );
    h.frames_until(|rt| rt.find("msg-3006").is_some());
    assert!(h.rt.find("author-3006").is_none());
    h.click("open-plugins");
    h.click("compact");
    h.click("close-settings");
    h.frames_until(|rt| rt.find("author-3006").is_some());
    assert!(h.rt.state.compact);
}

#[test]
fn unsent_text_stays_with_its_channel() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("composer");
    h.rt.key(KeyEvent {
        key: Key::Text("half a thought".into()),
        mods: Mods::default(),
    });
    h.click("channel-2102");
    assert!(h.rt.state.client().unwrap().composer.text.is_empty());
    h.click("channel-2101");
    assert_eq!(h.rt.state.client().unwrap().composer.text, "half a thought");
    h.click("home");
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    assert_eq!(h.rt.state.client().unwrap().composer.text, "half a thought");
}

#[test]
fn spoiler_attachments_stay_hidden_until_clicked() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    let fake = h.rt.state.backend.replay.as_ref().unwrap();
    fake.dispatch(
        "MESSAGE_CREATE",
        serde_json::json!({
            "id": "3160", "channel_id": "2101", "content": "", "timestamp": "",
            "author": {"id": "1001", "username": "ada"},
            "attachments": [{
                "id": "10", "filename": "SPOILER_ending.png", "size": 1000,
                "url": "https://example.invalid/SPOILER_ending.png",
                "content_type": "image/png", "width": 800, "height": 600,
            }],
        }),
    );
    h.frames_until(|rt| rt.find("file-3160-0").is_some());
    h.click("file-3160-0");
    assert!(h.rt.find("lightbox").is_none());
    h.click("file-3160-0");
    h.frames_until(|rt| rt.find("lightbox").is_some());
}

#[test]
fn direct_messages_show_when_someone_is_typing() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let fake = h.rt.state.backend.replay.as_ref().unwrap();
    fake.dispatch(
        "TYPING_START",
        serde_json::json!({"channel_id": "5000", "user_id": "1001", "timestamp": 1}),
    );
    h.frames_until(|rt| {
        rt.state.client().is_some_and(|client| {
            client
                .snapshot
                .channels
                .iter()
                .any(|item| item.id == ChannelId::new(5000) && item.typing)
        })
    });
}

#[test]
fn a_second_account_can_be_added_and_switched_to() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let first = h.rt.state.client().unwrap().session.id();
    h.click("status-picker");
    h.click("add-account");
    assert!(h.rt.find("cancel-add").is_some());
    h.click("cancel-add");
    assert_eq!(
        h.rt.state.client().map(|client| client.session.id()),
        Some(first)
    );

    h.click("status-picker");
    h.click("add-account");
    h.click("token");
    h.rt.key(KeyEvent {
        key: Key::Text("second-token".into()),
        mods: Mods::default(),
    });
    h.click("login");
    h.frames_until(connected);
    let second = h.rt.state.client().unwrap().session.id();
    assert_ne!(first, second);
    h.click("status-picker");
    h.click("account-0");
    assert_eq!(
        h.rt.state.client().map(|client| client.session.id()),
        Some(first)
    );
    assert_eq!(h.rt.state.other_accounts().count(), 1);

    h.click("open-plugins");
    h.click("logout");
    assert_eq!(
        h.rt.state.client().map(|client| client.session.id()),
        Some(second)
    );
    assert_eq!(h.rt.state.other_accounts().count(), 0);
}

#[test]
fn starting_a_thread_opens_it_under_the_channel() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3004").is_some());
    h.right_click("msg-3004");
    h.click("thread-3004");
    h.frames_until(|rt| {
        rt.state.client().is_some_and(|client| {
            client
                .channel
                .is_some_and(|channel| channel != ChannelId::new(2101))
                && client
                    .snapshot
                    .channel
                    .as_ref()
                    .is_some_and(|view| view.title.starts_with("#general › Talk is cheap"))
        })
    });
}

#[test]
fn unjoined_threads_offer_to_join() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("channel-2104").is_some());
    h.click("channel-2104");
    h.frames_until(|rt| rt.find("post-2121").is_some());
    h.click("post-2121");
    h.frames_until(|rt| rt.find("join-thread").is_some());
    assert!(h.rt.find("composer").is_none());
    h.click("join-thread");
    h.frames_until(|rt| rt.find("composer").is_some());
}

#[test]
fn server_notifications_can_be_changed_from_the_menu() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.rt.frame(0.5);
    h.right_click("guild-2000");
    h.click("alerts-all");
    h.frames_until(|rt| {
        rt.state
            .backend
            .replay
            .as_ref()
            .unwrap()
            .requests()
            .iter()
            .any(|request| {
                request.path == "/users/@me/guilds/2000/settings"
                    && request
                        .body
                        .as_ref()
                        .is_some_and(|body| body["message_notifications"] == 0)
            })
    });
    let alerts =
        h.rt.state
            .client()
            .unwrap()
            .snapshot
            .guilds()
            .find(|guild| guild.id == GuildId::new(2000))
            .unwrap()
            .alerts;
    assert_eq!(alerts, discidium_core::ALERT_ALL);
}
