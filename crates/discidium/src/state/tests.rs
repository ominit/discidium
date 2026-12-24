use discidium_replay::Recording;
use rune::{App, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

use super::*;

mod bots;
mod images;
mod members;
mod pickers;
mod preferences;
mod rail;
mod screens;
mod updating;
mod voice;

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
        Self::build_in(recording, web_app, None)
    }

    fn build_in(
        recording: Recording,
        web_app: Option<&str>,
        data_dir: Option<std::path::PathBuf>,
    ) -> Self {
        let tokio = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let handle = tokio.handle().clone();
        let replay = tokio.block_on(FakeDiscord::start(&recording)).unwrap();
        replay.respond("GET", "/web-app", 200, json!({"BUILD_NUMBER": "777777"}));
        replay.respond(
            "GET",
            "/experiments?with_guild_experiments=true",
            200,
            json!({"fingerprint": "1.a", "installation": "1.b"}),
        );
        let web_app = web_app.map(|page| WebApp {
            page: format!("{}{page}", replay.api_url()),
            api: replay.api_url(),
            remote_auth: replay.gateway_url(),
        });
        let rt = App::new(crate::spec())
            .init(move || {
                State::new(Backend {
                    runtime: handle,
                    wake: Arc::new(|| {}),
                    keychain: false,
                    notifications: false,
                    activity: crate::activity::Activity::default(),
                    audio: false,
                    fetch_images: false,
                    settings: crate::settings::Store::default(),
                    data_dir,
                    replay: Some(replay),
                    recorder: None,
                    updates: None,
                    web_app,
                })
            })
            .headless_runtime((1200.0, 760.0), Env::new(true, 1.0));
        Self { rt, _tokio: tokio }
    }

    fn state(&self) -> &State {
        &self.rt.state
    }

    fn change<R>(&mut self, change: impl FnOnce(&mut State) -> R) -> R {
        let mut result = None;
        self.rt.update(|state, _| result = Some(change(state)));
        result.unwrap()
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
    assert!(matches!(h.state().screen, Screen::Starting));
    h.frames_until(connected);
    assert_eq!(identified_build(h.state()), 777_777);
}

#[test]
fn the_installation_id_is_fetched_once_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let installation = |saved: Option<&str>| {
        if let Some(saved) = saved {
            std::fs::write(dir.path().join("installation"), saved).unwrap();
        }
        let mut h = Harness::build_in(
            Recording::demo(),
            Some("/web-app"),
            Some(dir.path().to_owned()),
        );
        h.frames_until(connected);
        h.state().properties.installation_id.clone().unwrap()
    };
    assert_eq!(installation(None), "1.b");
    let saved = std::fs::read_to_string(dir.path().join("installation")).unwrap();
    assert_eq!(saved, "1.b");
    assert_eq!(installation(Some("2.c")), "2.c");
}

#[test]
fn sessions_start_when_the_build_number_is_unavailable() {
    let mut h = Harness::with_web_app("/missing");
    h.frames_until(connected);
    assert_eq!(
        identified_build(h.state()),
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
    assert!(texts.iter().any(|text| text == "general"));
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
    let before = subscriptions(h.state());
    let recording = Recording::demo();
    let ready = recording
        .dispatches()
        .find(|dispatch| dispatch["t"] == "READY")
        .unwrap();
    let replay = h.state().backend.replay.as_ref().unwrap();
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
    assert!(h.state().client().unwrap().composer.text.is_empty());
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
fn the_plugins_page_turns_plugins_on_and_shows_their_options() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("open-settings");
    h.click("settings-plugins");
    h.click("dnd-idle");
    assert!(h.state().dnd_idle.settings().enabled);
    assert!(h.rt.find("idle-timeout").is_none());
    h.click("dnd-idle-options");
    h.click("idle-timeout");
    assert_eq!(
        h.state().dnd_idle.settings().idle_after,
        Duration::from_mins(15)
    );
    h.click("idle-pushes");
    assert!(!h.state().dnd_idle.settings().push_while_idle);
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
    h.state()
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
                audio: false,
                fetch_images: false,
                settings: crate::settings::Store::default(),
                data_dir: None,
                replay: None,
                recorder: None,
                updates: None,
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
    let fake = h.state().backend.replay.as_ref().unwrap();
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
    assert_eq!(h.state().title, "(1) Discidium");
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
        h.state().client().unwrap().composer.text,
        "Did the parser rewrite land, @Ada?"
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
    h.click("confirm-yes");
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
        path: "/detectables/games-v1.json".to_owned(),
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
        let presences: Vec<serde_json::Value> = h
            .state()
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
            h.state().games.playing(),
            h.state().settings.share_games,
            h.state().client().map(|client| client.connection.clone()),
        );
    };
    wait(&mut h, true);
    let (game, _) = h.state().games.playing().unwrap();
    assert_eq!(game.name, "Test Game");
    assert!(h.rt.find("game-activity").is_none());
    h.change(|state| state.change_settings(|settings| settings.game_button = true));
    h.click("open-settings");
    h.click("close-settings");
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
            audio: false,
            fetch_images: false,
            settings: crate::settings::Store::at(path.clone()),
            data_dir: None,
            replay: None,
            recorder: None,
            updates: None,
            web_app: None,
        })
    };
    let mut first = start();
    first.change_settings(|settings| {
        settings.typing_button = true;
        settings.dnd_idle = true;
        settings.share_games = false;
    });
    first.toggle_silent_typing();
    first.cycle_idle_timeout();
    let second = start();
    assert!(second.settings.silent_typing);
    let dnd = second.dnd_idle.settings();
    assert!(dnd.enabled);
    assert_eq!(dnd.idle_after, Duration::from_mins(15));
    assert!(!second.settings.share_games);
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
    let client = h.state().client().unwrap();
    assert_eq!(
        client.draft,
        Draft::Edit {
            id: discidium_core::model::MessageId::new(3002)
        }
    );
    assert_eq!(client.composer.text, "Did the parser rewrite land, @Ada?");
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
fn a_dropped_file_goes_out_with_the_message() {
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
    assert_eq!(h.state().client().unwrap().files.len(), 1);
    h.change(|state| state.send());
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
        texts.iter().any(|text| text == "parser rewrite"),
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
fn reacting_from_the_menu_adds_a_reaction() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3004").is_some());
    h.right_click("msg-3004");
    h.click("pick-3004-0");
    assert!(h.rt.find("message-actions").is_none());
    h.frames_until(|rt| rt.find("reaction-3004-0").is_some());
    let reactions = &h
        .state()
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
                request.path == "/users/@me/guilds/settings"
                    && request.body.as_ref().is_some_and(|body| {
                        body["guilds"]["2000"]["channel_overrides"]["2102"]["muted"] == true
                    })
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
    let fake = h.state().backend.replay.as_ref().unwrap();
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
    let fake = h.state().backend.replay.as_ref().unwrap();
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
    h.frames_until(|rt| {
        rt.state
            .client()
            .is_some_and(|client| client.message(MessageId::new(3101)).is_some())
    });
    h.change(|state| state.jump_to(MessageId::new(2999)));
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
fn a_pasted_image_goes_out_with_the_message() {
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
    assert_eq!(h.state().client().unwrap().files.len(), 1);
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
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
    assert!(h.state().client().unwrap().composer.text.is_empty());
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
    assert!(h.change(|state| state.open_link(ChannelId::new(2102), Some(MessageId::new(3202)))));
    h.frames_until(|rt| {
        rt.state.client().is_some_and(|client| {
            client.channel == Some(ChannelId::new(2102))
                && client.highlight == Some(MessageId::new(3202))
        })
    });
    assert!(!h.change(|state| state.open_link(ChannelId::new(999), None)));
    let link = &h
        .state()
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
    let channel = |h: &Harness| h.state().client().and_then(|client| client.channel);
    press(&mut h, Key::Down, alt);
    assert_eq!(channel(&h), Some(ChannelId::new(2110)));
    press(&mut h, Key::Down, alt);
    assert_eq!(channel(&h), Some(ChannelId::new(2102)));
    press(&mut h, Key::Up, alt);
    assert_eq!(channel(&h), Some(ChannelId::new(2110)));
    press(&mut h, Key::Down, Mods { ctrl: true, ..alt });
    assert_eq!(
        h.state().client().map(|client| client.place),
        Some(Place::Guild(GuildId::new(4000)))
    );
    press(&mut h, Key::Up, Mods { ctrl: true, ..alt });
    press(&mut h, Key::Up, Mods { ctrl: true, ..alt });
    assert_eq!(
        h.state().client().map(|client| client.place),
        Some(Place::Home)
    );
}

#[test]
fn clicking_an_image_opens_it_large() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    let fake = h.state().backend.replay.as_ref().unwrap();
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
    let lightbox = h.state().client().unwrap().lightbox.clone().unwrap();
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
    let unread = h
        .state()
        .client()
        .unwrap()
        .snapshot
        .channels
        .iter()
        .any(|item| item.id == ChannelId::new(2101) && item.unread);
    assert!(unread);
    assert!(
        h.state()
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
fn leaving_a_server_asks_first() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.rt.frame(0.5);
    h.right_click("guild-2000");
    h.click("context-leave");
    assert!(h.rt.find("guild-2000").is_some());
    h.click("confirm-yes");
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
    h.change(|state| state.join_field().replace_text("https://discord.gg/rusty"));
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
    h.change(|state| {
        state
            .status_field()
            .replace_text("Writing a Discord client")
    });
    h.click("custom-status");
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    assert_eq!(
        h.state()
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
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.dispatch(
        "MESSAGE_CREATE",
        serde_json::json!({
            "id": "3006", "channel_id": "2101", "content": "one more thing", "timestamp": "2026-11-30T18:04:30.000000+00:00",
            "author": {"id": "1002", "username": "grace", "global_name": "Grace"},
        }),
    );
    h.frames_until(|rt| rt.find("msg-3006").is_some());
    assert!(h.rt.find("author-3006").is_none());
    h.click("open-settings");
    h.click("settings-appearance");
    h.click("compact");
    h.click("close-settings");
    h.frames_until(|rt| rt.find("author-3006").is_some());
    assert!(h.state().settings.compact);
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
    assert!(h.state().client().unwrap().composer.text.is_empty());
    h.click("channel-2101");
    assert_eq!(h.state().client().unwrap().composer.text, "half a thought");
    h.click("home");
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    assert_eq!(h.state().client().unwrap().composer.text, "half a thought");
}

#[test]
fn spoiler_attachments_stay_hidden_until_clicked() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    let fake = h.state().backend.replay.as_ref().unwrap();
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
    let fake = h.state().backend.replay.as_ref().unwrap();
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
    let first = h.state().client().unwrap().session.id();
    h.click("status-picker");
    h.click("add-account");
    assert!(h.rt.find("cancel-add").is_some());
    h.click("cancel-add");
    assert_eq!(
        h.state().client().map(|client| client.session.id()),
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
    let second = h.state().client().unwrap().session.id();
    assert_ne!(first, second);
    h.click("status-picker");
    h.click("account-0");
    assert_eq!(
        h.state().client().map(|client| client.session.id()),
        Some(first)
    );
    assert_eq!(h.state().other_accounts().count(), 1);

    h.click("open-settings");
    h.click("logout");
    assert_eq!(
        h.state().client().map(|client| client.session.id()),
        Some(second)
    );
    assert_eq!(h.state().other_accounts().count(), 0);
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
                    .is_some_and(|view| view.title.starts_with("Talk is cheap"))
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
                request.path == "/users/@me/guilds/settings"
                    && request
                        .body
                        .as_ref()
                        .is_some_and(|body| body["guilds"]["2000"]["message_notifications"] == 0)
            })
    });
    let alerts = h
        .state()
        .client()
        .unwrap()
        .snapshot
        .guilds()
        .find(|guild| guild.id == GuildId::new(2000))
        .unwrap()
        .alerts;
    assert_eq!(alerts, discidium_core::ALERT_ALL);
}

fn code_stage(rt: &mut Runtime<State>) -> Option<&CodeStage> {
    rt.state
        .login_form_mut()
        .and_then(|form| form.code.as_ref())
        .map(|code| &code.stage)
}

#[test]
fn a_login_code_that_stops_can_be_replaced() {
    let mut h = Harness::with_web_app("/web-app");
    h.frames_until(connected);
    h.change(|state| state.logout());
    assert!(matches!(
        code_stage(&mut h.rt),
        Some(CodeStage::Loading | CodeStage::Stopped(_))
    ));
    h.frames_until(|rt| rt.find("new-code").is_some());
    h.click("new-code");
    assert!(h.rt.find("new-code").is_none() || code_stage(&mut h.rt).is_some());

    let attempt = h.change(|state| {
        let form = state.login_form_mut().unwrap();
        form.code.as_ref().unwrap().attempt()
    });
    let code = "https://discord.com/ra/abc".to_owned();
    h.change(|state| {
        state.code_update(
            attempt,
            CodeUpdate::Step(discidium_core::RemoteAuthStep::Code(code)),
        )
    });
    assert!(matches!(code_stage(&mut h.rt), Some(CodeStage::Ready(_))));
    h.change(|state| state.code_update(attempt - 1, CodeUpdate::Token("stale".to_owned())));
    assert!(h.change(|state| state.login_form_mut().is_some()));
    h.change(|state| state.code_update(attempt, CodeUpdate::Token("replay".to_owned())));
    h.frames_until(connected);
}

#[test]
fn login_works_without_a_code_when_replaying() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("open-settings");
    h.click("logout");
    h.frames_until(|rt| rt.find("login").is_some());
    assert!(code_stage(&mut h.rt).is_none());
    assert!(h.rt.find("login-code").is_none());
}

fn poll_votes(rt: &Runtime<State>) -> Option<Vec<(u32, bool)>> {
    let client = rt.state.client()?;
    let messages = &client.snapshot.channel.as_ref()?.messages;
    let poll = messages.iter().find_map(|message| message.poll.as_ref())?;
    Some(
        poll.answers
            .iter()
            .map(|answer| (answer.count, answer.mine))
            .collect(),
    )
}

#[test]
fn clicking_a_poll_answer_moves_the_vote() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.change(|state| {
        let client = state.client_mut().unwrap();
        client.place = Place::Guild(GuildId::new(4000));
        client.open(ChannelId::new(4102));
    });
    h.frames_until(|rt| rt.find("answer-3301-2").is_some());
    assert_eq!(
        poll_votes(&h.rt),
        Some(vec![(5, true), (2, false), (1, false)])
    );
    h.click("answer-3301-2");
    h.frames_until(|rt| poll_votes(rt).is_some_and(|votes| votes[1].1));
    for _ in 0..20 {
        h.rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        poll_votes(&h.rt),
        Some(vec![(4, false), (3, true), (1, false)])
    );
}

fn posted(rt: &Runtime<State>, method: &str, path: &str) -> Vec<serde_json::Value> {
    rt.state
        .backend
        .replay
        .iter()
        .flat_map(FakeDiscord::requests)
        .filter(|request| request.method == method && request.path == path)
        .map(|request| request.body.unwrap_or_default())
        .collect()
}

fn in_general() -> Harness {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h
}

#[test]
fn messages_from_blocked_people_are_folded_away() {
    let mut h = in_general();
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.dispatch(
        "RELATIONSHIP_ADD",
        json!({"id": "1002", "type": 2, "user": {"id": "1002", "username": "grace"}}),
    );
    h.frames_until(|rt| rt.find("show-blocked-3005").is_some());
    let before = h
        .state()
        .client()
        .unwrap()
        .session
        .cache()
        .mentions(ChannelId::new(2102));
    let fake = h.state().backend.replay.as_ref().unwrap();
    for id in ["3950", "3951"] {
        fake.dispatch(
            "MESSAGE_CREATE",
            json!({
                "id": id, "channel_id": "2102", "content": "<@1000>", "timestamp": "",
                "author": {"id": "1002", "username": "grace"},
                "mentions": [{"id": "1000", "username": "you"}],
            }),
        );
    }
    h.frames_until(|rt| {
        let client = rt.state.client().unwrap();
        let cache = client.session.cache();
        cache
            .channel(ChannelId::new(2102))
            .is_some_and(|channel| channel.last_message_id == Some(MessageId::new(3951)))
    });
    let client = h.state().client().unwrap();
    assert_eq!(
        client.session.cache().mentions(ChannelId::new(2102)),
        before
    );
    h.click("show-blocked-3005");
    h.frames_until(|rt| rt.find("show-blocked-3005").is_none());
    assert!(h.rt.find("msg-3005").is_some());
}

#[test]
fn blocking_and_unblocking_from_a_profile() {
    let mut h = in_general();
    h.change(|state| state.open_profile(discidium_core::model::UserId::new(1003), Spot::default()));
    h.frames_until(|rt| rt.find("profile-block").is_some());
    h.click("profile-block");
    let path = "/users/@me/relationships/1003";
    assert!(posted(&h.rt, "PUT", path).is_empty());
    h.click("confirm-yes");
    h.frames_until(|rt| !posted(rt, "PUT", path).is_empty());
    assert_eq!(posted(&h.rt, "PUT", path), [json!({"type": 2})]);
}

#[test]
fn forwarding_sends_a_reference_to_the_chosen_channel() {
    let mut h = in_general();
    h.change(|state| state.start_forward(MessageId::new(3005)));
    h.change(|state| state.pick(Some(Target::Channel(ChannelId::new(2102)))));
    let path = "/channels/2102/messages";
    h.frames_until(|rt| !posted(rt, "POST", path).is_empty());
    let body = posted(&h.rt, "POST", path).remove(0);
    assert_eq!(
        body["message_reference"],
        json!({"type": 1, "guild_id": "2000", "message_id": "3005", "channel_id": "2101"})
    );
    assert_eq!(
        h.state().client().unwrap().channel,
        Some(ChannelId::new(2101))
    );
}

#[test]
fn the_emoji_panel_fills_the_composer_and_reacts() {
    let mut h = in_general();
    h.click("emoji-button");
    h.frames_until(|rt| rt.find("emoji-search").is_some());
    h.change(|state| state.emoji_field().insert("fire"));
    h.frames_until(|rt| rt.find("emoji-🔥").is_some());
    h.click("emoji-🔥");
    assert_eq!(h.state().client().unwrap().composer.text, "🔥");
    assert!(h.state().client().unwrap().emoji.is_none());

    h.change(|state| state.react_with_any(MessageId::new(3005)));
    h.change(|state| state.emoji_field().insert("tada"));
    h.rt.frame(1.0 / 60.0);
    h.change(|state| state.pick_emoji(None));
    h.frames_until(|rt| {
        rt.state
            .backend
            .replay
            .iter()
            .flat_map(FakeDiscord::requests)
            .any(|request| {
                request.method == "PUT"
                    && request
                        .path
                        .starts_with("/channels/2101/messages/3005/reactions/%F0%9F%8E%89/@me")
            })
    });
}

#[test]
fn a_friend_request_goes_out_by_username() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("friends-add");
    h.frames_until(|rt| rt.find("friend-username").is_some());
    h.change(|state| state.friend_field().insert(" @Hopper "));
    h.click("friend-request");
    let path = "/users/@me/relationships";
    h.frames_until(|rt| {
        rt.state.client().is_some_and(|client| {
            let mut friends = client.snapshot.friends.iter();
            friends.any(|friend| friend.username == "hopper")
        })
    });
    assert_eq!(
        posted(&h.rt, "POST", path),
        [json!({"username": "hopper", "discriminator": null})]
    );
}

fn block_grace(h: &mut Harness) {
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.dispatch(
        "RELATIONSHIP_ADD",
        json!({"id": "1002", "type": 2, "user": {"id": "1002", "username": "grace"}}),
    );
    h.frames_until(|rt| rt.find("show-blocked-3005").is_some());
}

fn says(h: &mut Harness, id: &str, author: &str, extra: serde_json::Value) {
    let mut message = json!({
        "id": id, "channel_id": "2101", "content": "hi", "timestamp": "",
        "author": {"id": author, "username": "someone"},
    });
    for (name, value) in extra.as_object().unwrap() {
        message[name] = value.clone();
    }
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.dispatch("MESSAGE_CREATE", message);
    let id: MessageId = id.parse().unwrap();
    h.frames_until(|rt| {
        let cache = rt.state.client().unwrap().session.cache();
        cache
            .messages(ChannelId::new(2101))
            .is_some_and(|messages| messages.get(id).is_some())
    });
}

#[test]
fn jumping_to_a_folded_message_unfolds_it() {
    let mut h = in_general();
    block_grace(&mut h);
    says(&mut h, "3960", "1002", json!({}));
    says(&mut h, "3961", "1002", json!({}));
    assert!(h.rt.find("msg-3961").is_none());
    h.change(|state| state.jump_to(MessageId::new(3961)));
    h.frames_until(|rt| rt.find("msg-3961").is_some());
    assert_eq!(h.state().client().unwrap().notice, None);
}

#[test]
fn the_new_line_shows_above_a_folded_message() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.dispatch(
        "RELATIONSHIP_ADD",
        json!({"id": "1003", "type": 2, "user": {"id": "1003", "username": "linus"}}),
    );
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("show-blocked-3004").is_some());
    assert!(h.rt.find("new-3004").is_some());
}

#[test]
fn up_skips_forwarded_messages() {
    let mut h = in_general();
    says(
        &mut h,
        "3970",
        "1000",
        json!({
            "content": "",
            "message_snapshots": [{"message": {"content": "someone else's words"}}],
        }),
    );
    h.frames_until(|rt| rt.find("msg-3970").is_some());
    h.change(|state| state.edit_last());
    assert_ne!(
        h.state().client().unwrap().composer.text,
        "someone else's words"
    );
    assert_ne!(
        h.state().client().unwrap().draft,
        Draft::Edit {
            id: MessageId::new(3970)
        }
    );
}

#[test]
fn a_forward_remembers_where_it_came_from() {
    let mut h = in_general();
    h.change(|state| state.start_forward(MessageId::new(3005)));
    h.change(|state| state.select_home());
    h.change(|state| state.pick(Some(Target::Channel(ChannelId::new(2102)))));
    let path = "/channels/2102/messages";
    h.frames_until(|rt| !posted(rt, "POST", path).is_empty());
    assert_eq!(
        posted(&h.rt, "POST", path)[0]["message_reference"]["channel_id"],
        "2101"
    );
}

#[test]
fn pasting_a_file_while_editing_leaves_the_edit_alone() {
    let mut h = in_general();
    says(&mut h, "3980", "1000", json!({"content": "my words"}));
    h.frames_until(|rt| rt.find("msg-3980").is_some());
    h.change(|state| state.start_edit(MessageId::new(3980)));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.txt");
    std::fs::write(&path, "x").unwrap();
    h.change(|state| state.stage(vec![path]));
    assert_eq!(h.state().client().unwrap().composer.text, "my words");
    assert_eq!(h.state().client().unwrap().files.len(), 1);
    assert!(posted(&h.rt, "POST", "/channels/2101/messages").is_empty());
}

#[test]
fn a_profile_fills_in_once_it_loads() {
    let mut h = in_general();
    h.click("author-3005");
    h.frames_until(|rt| {
        rt.state.client().is_some_and(|client| {
            let profile = client.snapshot.profile.as_ref();
            profile.is_some_and(|profile| profile.bio.is_some())
        })
    });
    let profile = h
        .state()
        .client()
        .unwrap()
        .snapshot
        .profile
        .clone()
        .unwrap();
    assert_eq!(profile.bio.unwrap().text, "Writes parsers for fun.");
    assert_eq!(profile.pronouns.as_deref(), Some("they/them"));
    assert_eq!(profile.mutual_guilds, ["Rust Corner"]);
    let asked = |rt: &Runtime<State>| {
        rt.state
            .backend
            .replay
            .iter()
            .flat_map(FakeDiscord::requests)
            .filter(|request| request.path.starts_with("/users/1002/profile"))
            .count()
    };
    h.click("profile-close");
    h.click("author-3005");
    for _ in 0..20 {
        h.rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(asked(&h.rt), 1);
}

fn shown_text(rt: &Runtime<State>, wanted: &str) -> bool {
    rt.state
        .client()
        .and_then(|client| client.snapshot.channel.as_ref())
        .is_some_and(|channel| {
            let mut messages = channel.messages.iter();
            messages.any(|message| message.content == wanted)
        })
}

fn type_command(h: &mut Harness, text: &str) {
    h.change(|state| {
        let composer = state.composer_field();
        composer.clear();
        composer.insert(text);
    });
    h.frames_until(|rt| {
        rt.state
            .client()
            .is_some_and(|client| client.completion.is_some())
    });
    h.frames_until(|rt| rt.find("completion-0").is_some());
    h.click("completion-0");
    h.frames_until(|rt| rt.find("form-submit").is_some());
}

#[test]
fn a_slash_command_asks_for_its_options_and_runs() {
    let mut h = in_general();
    type_command(&mut h, "/ro");
    h.click("form-submit");
    h.frames_until(|rt| rt.find("form-error").is_some());
    h.change(|state| state.form_field(0).insert("20"));
    h.click("form-1-yes");
    h.click("form-submit");
    h.frames_until(|rt| shown_text(rt, "You rolled a die with 20 sides."));
    assert!(h.state().client().unwrap().form.is_none());
    let sent = posted(&h.rt, "POST", "/interactions").remove(0);
    assert_eq!(sent["type"], 2);
    assert_eq!(sent["application_id"], "1004");
    assert_eq!(
        sent["data"]["options"],
        json!([
            {"type": 4, "name": "sides", "value": 20},
            {"type": 5, "name": "secret", "value": true},
        ])
    );
    let client = h.state().client().unwrap();
    let messages = &client.snapshot.channel.as_ref().unwrap().messages;
    let answer = messages.last().unwrap();
    assert!(answer.private);
    assert_eq!(
        answer
            .reply
            .as_ref()
            .map(|reply| (reply.author.as_deref(), reply.text.as_str())),
        Some((Some("You"), "used /roll"))
    );
}

#[test]
fn a_form_from_an_app_can_be_filled_in() {
    let mut h = in_general();
    type_command(&mut h, "/feed");
    h.click("form-submit");
    h.frames_until(|rt| {
        rt.state
            .client()
            .and_then(|client| client.form.as_ref())
            .is_some_and(|form| form.title == "Send feedback")
    });
    h.change(|state| state.form_field(0).insert("More dice"));
    h.rt.frame(0.0);
    h.click("form-submit");
    h.frames_until(|rt| shown_text(rt, "Thanks, the team will read it."));
    let sent = posted(&h.rt, "POST", "/interactions").remove(1);
    assert_eq!(sent["type"], 5);
    assert_eq!(
        sent["data"]["components"],
        json!([{"type": 1, "components": [
            {"type": 4, "custom_id": "text", "value": "More dice"},
        ]}])
    );
}

#[test]
fn escape_closes_a_form_and_text_with_a_slash_still_sends() {
    let mut h = in_general();
    type_command(&mut h, "/roll");
    h.change(|state| state.escape());
    assert!(h.state().client().unwrap().form.is_none());
    h.change(|state| state.composer_field().insert("/shrug fine"));
    h.change(|state| state.send());
    let path = "/channels/2101/messages";
    h.frames_until(|rt| !posted(rt, "POST", path).is_empty());
    assert_eq!(posted(&h.rt, "POST", path)[0]["content"], "/shrug fine");
}

#[test]
fn a_message_that_is_too_long_stays_in_the_composer() {
    let mut h = in_general();
    h.change(|state| state.composer_field().insert(&"a".repeat(2003)));
    assert_eq!(h.state().client().unwrap().characters_left(), Some(-3));
    h.change(|state| state.send());
    let client = h.state().client().unwrap();
    assert_eq!(
        client.notice.as_deref(),
        Some("That message is 3 characters too long.")
    );
    assert_eq!(client.composer.text.len(), 2003);
    assert!(posted(&h.rt, "POST", "/channels/2101/messages").is_empty());
}

#[test]
fn recent_mentions_open_from_anywhere_and_jump() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("open-mentions");
    h.frames_until(|rt| rt.find("search-hit-3005").is_some());
    h.click("search-hit-3005");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    assert_eq!(
        h.state().client().unwrap().channel,
        Some(ChannelId::new(2101))
    );
    h.click("open-mentions");
    assert!(h.state().client().unwrap().search.is_none());
}

#[test]
fn a_shared_name_never_picks_someone_for_you() {
    let mut h = in_general();
    says(
        &mut h,
        "3990",
        "1777",
        json!({
            "guild_id": "2000",
            "author": {"id": "1777", "username": "grace_two", "global_name": "Grace"},
            "member": {"roles": []},
        }),
    );
    let client = h.state().client().unwrap();
    let cache = client.session.cache();
    let ids = |guild: u64, name: &str| -> Vec<u64> {
        let mut found: Vec<u64> = cache
            .find_users(Some(GuildId::new(guild)), name)
            .into_iter()
            .map(|user| user.id.get())
            .collect();
        found.sort_unstable();
        found
    };
    assert_eq!(ids(2000, "Grace"), [1002, 1777]);
    assert_eq!(ids(2000, "@grace"), [1002]);
    assert_eq!(ids(2000, "@grace_two"), [1777]);
    assert!(ids(4000, "Grace").is_empty());
}

#[test]
fn a_command_runs_where_its_form_was_opened() {
    let mut h = in_general();
    type_command(&mut h, "/ro");
    h.change(|state| state.form_field(0).insert("6"));
    h.change(|state| state.reveal_channel(ChannelId::new(2102)));
    h.change(|state| state.submit_form());
    h.frames_until(|rt| !posted(rt, "POST", "/interactions").is_empty());
    let sent = posted(&h.rt, "POST", "/interactions").remove(0);
    assert_eq!(sent["channel_id"], "2101");
}

#[test]
fn editing_a_message_never_turns_into_a_command() {
    let mut h = in_general();
    type_command(&mut h, "/ro");
    h.change(|state| state.escape());
    says(&mut h, "3991", "1000", json!({"content": "/roll"}));
    h.frames_until(|rt| rt.find("msg-3991").is_some());
    h.change(|state| state.start_edit(MessageId::new(3991)));
    for _ in 0..5 {
        h.rt.frame(1.0 / 60.0);
    }
    assert!(h.state().client().unwrap().completion.is_none());
}

#[test]
fn a_long_caption_is_kept_when_a_file_is_pasted() {
    let mut h = in_general();
    h.change(|state| state.composer_field().insert(&"a".repeat(2100)));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.txt");
    std::fs::write(&path, "x").unwrap();
    h.change(|state| state.stage(vec![path]));
    h.change(|state| state.send());
    let client = h.state().client().unwrap();
    assert_eq!(client.composer.text.len(), 2100);
    assert_eq!(client.files.len(), 1);
    assert!(client.notice.is_some());
}

#[test]
fn commands_load_again_after_a_new_session() {
    let mut h = in_general();
    type_command(&mut h, "/ro");
    h.change(|state| state.escape());
    let ready = Recording::demo()
        .dispatches()
        .find(|payload| payload["t"] == "READY")
        .unwrap()["d"]
        .clone();
    let channel = ChannelId::new(2101);
    let commands = |rt: &Runtime<State>| {
        let client = rt.state.client().unwrap();
        client.session.cache().commands(channel).count()
    };
    assert_eq!(commands(&h.rt), 2);
    h.state()
        .backend
        .replay
        .as_ref()
        .unwrap()
        .dispatch("READY", ready);
    h.frames_until(|rt| commands(rt) == 0);
    type_command(&mut h, "/feed");
    assert_eq!(commands(&h.rt), 2);
    assert_eq!(h.state().client().unwrap().notice, None);
}

fn type_into(h: &mut Harness, field: &str, words: &str) {
    h.click(field);
    h.rt.key(KeyEvent {
        key: Key::Text(words.into()),
        mods: Mods::default(),
    });
}

fn login_harness(login_reply: serde_json::Value, status: u16) -> Harness {
    let mut h = Harness::with_web_app("/web-app");
    h.frames_until(connected);
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.respond("POST", "/auth/login", status, login_reply);
    h.change(|state| state.logout());
    h.frames_until(|rt| rt.find("login-name").is_some());
    type_into(&mut h, "login-name", "ada@example.com");
    type_into(&mut h, "password", "correct horse");
    h.click("login");
    h
}

#[test]
fn a_password_and_a_code_log_in() {
    let mut h = login_harness(
        json!({"mfa": true, "ticket": "t", "totp": true, "backup": true}),
        200,
    );
    h.frames_until(|rt| rt.find("second-code").is_some());
    h.state().backend.replay.as_ref().unwrap().respond(
        "POST",
        "/auth/mfa/totp",
        200,
        json!({"token": "replay"}),
    );
    type_into(&mut h, "second-code", "123 456");
    h.click("login");
    h.frames_until(connected);
    let requests = h.state().backend.replay.as_ref().unwrap().requests();
    let body = |path: &str| {
        requests
            .iter()
            .find(|request| request.path == path)
            .and_then(|request| request.body.clone())
            .unwrap()
    };
    assert_eq!(body("/auth/login")["password"], "correct horse");
    assert_eq!(body("/auth/mfa/totp")["code"], "123456");
}

#[test]
fn a_captcha_opens_in_the_browser_and_can_be_cancelled() {
    let mut h = login_harness(
        json!({
            "captcha_key": ["captcha-required"],
            "captcha_service": "hcaptcha",
            "captcha_sitekey": "site",
        }),
        400,
    );
    h.frames_until(|rt| rt.find("reopen-captcha").is_some());
    let opened = h.rt.take_url_requests();
    assert_eq!(opened.len(), 1);
    assert!(opened[0].starts_with("http://127.0.0.1:"), "{opened:?}");
    h.click("reopen-captcha");
    assert_eq!(h.rt.take_url_requests(), opened);
    h.click("cancel-captcha");
    assert!(h.rt.find("captcha").is_none());
    assert!(!h.state().login_form().unwrap().busy());
}

#[test]
fn a_refused_password_says_so_and_a_token_still_works() {
    let mut h = login_harness(
        json!({"code": 50035, "errors": {"login": {"_errors": [
            {"code": "INVALID_LOGIN", "message": "Login or password is invalid."}
        ]}}}),
        400,
    );
    h.frames_until(|rt| rt.find("login-error").is_some());
    assert!(
        h.texts()
            .contains(&"Login or password is invalid.".to_owned())
    );
    h.click("use-token");
    assert!(h.rt.find("password").is_none());
    type_into(&mut h, "token", "replay");
    h.click("login");
    h.frames_until(connected);
}
