use discidium_core::model::{Status, UserId, UserSettings};

use super::*;
use crate::state::profile::ProfileTab;

const SETTINGS: &str = "/users/@me/settings-proto/1";
const HOUR_MS: u64 = 60 * 60 * 1000;

fn has(h: &mut Harness, key: &str) -> bool {
    h.rt.find(key).is_some()
}

fn rect(h: &Harness, key: &str) -> [f32; 4] {
    h.rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .target
}

fn card() -> Harness {
    let mut h = Harness::demo();
    h.frames_until(|rt| {
        let client = rt.state.client();
        client.is_some_and(|client| client.connection == ConnectionState::Connected)
    });
    h.click("status-picker");
    h.frames_until(|rt| rt.find("edit-profile").is_some());
    h
}

fn press(h: &mut Harness, key: Key) {
    h.rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    h.rt.frame(0.3);
}

fn focus(h: &mut Harness, key: &'static str) {
    h.rt.update(move |_, tx| tx.focus(key, true));
    h.rt.frame(0.3);
}

fn hover(h: &mut Harness, x: f32, y: f32) {
    h.rt.pointer_move(x, y);
    h.rt.frame(0.02);
}

fn rest(h: &mut Harness, key: &str) {
    h.rt.frame(0.3);
    let (x, y) = h.rt.find(key).unwrap();
    hover(h, x, y);
    for _ in 0..30 {
        h.rt.frame(0.02);
    }
}

fn saved(rt: &Runtime<State>) -> Vec<UserSettings> {
    posted(rt, "PATCH", SETTINGS)
        .iter()
        .filter_map(|body| UserSettings::from_proto(body["settings"].as_str()?))
        .collect()
}

fn told(rt: &Runtime<State>, status: &str) -> bool {
    let fake = rt.state.backend.replay.as_ref().unwrap();
    fake.sent()
        .iter()
        .rfind(|payload| payload["op"] == 3)
        .is_some_and(|payload| payload["d"]["status"] == status)
}

#[test]
fn the_card_shows_who_you_are() {
    let mut h = card();
    for key in [
        "edit-custom-status",
        "user-status",
        "user-accounts",
        "user-copy-id",
    ] {
        assert!(has(&mut h, key), "{key}");
    }
    assert!(h.texts().iter().any(|text| text == "You"));
    assert!(!has(&mut h, "user-status-menu"));
    h.click("edit-profile");
    assert!(!has(&mut h, "user-card"));
    let page = h.state().client().unwrap().settings;
    assert_eq!(page, Some(SettingsPage::Profile));
}

#[test]
fn the_card_stays_inside_a_small_window() {
    let mut h = card();
    for window in [(720.0, 480.0), (1200.0, 760.0), (1900.0, 1000.0)] {
        h.rt.core_mut().set_viewport(window, 1.0);
        h.change(|state| {
            state
                .user_submenus()
                .unwrap()
                .open(super::super::user_card::MENU, "user-status");
        });
        h.rt.frame(0.5);
        for key in ["user-card", "user-status-menu"] {
            let [x, y, w, height] = rect(&h, key);
            assert!(x >= 0.0 && x + w <= window.0, "{key} {x} + {w}");
            assert!(y >= 0.0 && y + height <= window.1, "{key} {y} + {height}");
        }
    }
}

#[test]
fn clicking_a_status_sets_it_for_good() {
    let mut h = card();
    h.click("user-status");
    h.click("status-idle");
    assert!(!has(&mut h, "user-card"));
    h.frames_until(|rt| told(rt, "idle") && !saved(rt).is_empty());
    let settings = saved(&h.rt);
    assert_eq!(settings[0].status, Some(Status::Idle));
    assert_eq!(settings[0].status_expires_ms, None);
}

#[test]
fn the_keyboard_sets_a_status_for_an_hour() {
    let mut h = card();
    focus(&mut h, "user-status");
    press(&mut h, Key::Right);
    assert!(has(&mut h, "user-status-menu"));
    press(&mut h, Key::Down);
    press(&mut h, Key::Down);
    press(&mut h, Key::Right);
    assert!(has(&mut h, "status-dnd-menu"));
    press(&mut h, Key::Down);
    press(&mut h, Key::Enter);
    assert!(!has(&mut h, "user-card"));
    h.frames_until(|rt| told(rt, "dnd") && !saved(rt).is_empty());
    let settings = saved(&h.rt);
    assert_eq!(settings[0].status, Some(Status::Dnd));
    let left = settings[0].status_expires_ms.unwrap() - unix_ms();
    assert!(left > HOUR_MS - 60_000 && left <= HOUR_MS, "{left}");
    assert!(h.state().client().unwrap().is_undisturbed());
}

#[test]
fn escape_and_left_close_one_submenu_at_a_time() {
    for key in [Key::Escape, Key::Left] {
        let mut h = card();
        focus(&mut h, "user-status");
        press(&mut h, Key::Right);
        press(&mut h, Key::Down);
        press(&mut h, Key::Right);
        assert!(has(&mut h, "status-idle-menu"));
        press(&mut h, key.clone());
        assert!(!has(&mut h, "status-idle-menu"), "{key:?}");
        assert!(has(&mut h, "user-status-menu"));
        press(&mut h, key.clone());
        assert!(!has(&mut h, "user-status-menu"));
        assert!(has(&mut h, "user-card"));
        press(&mut h, key.clone());
        assert_eq!(has(&mut h, "user-card"), key == Key::Left);
    }
}

#[test]
fn resting_on_a_row_opens_its_submenu_and_a_neighbour_closes_it() {
    let mut h = card();
    rest(&mut h, "user-status");
    assert!(has(&mut h, "user-status-menu"));
    rest(&mut h, "status-invisible");
    assert!(has(&mut h, "status-invisible-menu"));
    rest(&mut h, "status-online");
    assert!(!has(&mut h, "status-invisible-menu"));
    rest(&mut h, "user-accounts");
    assert!(!has(&mut h, "user-status-menu"));
    assert!(has(&mut h, "user-accounts-menu"));
    rest(&mut h, "user-copy-id");
    assert!(!has(&mut h, "user-accounts-menu"));
}

#[test]
fn a_submenu_survives_a_diagonal_move_towards_it() {
    let mut h = card();
    rest(&mut h, "user-status");
    let [left, top, _, height] = rect(&h, "user-status-menu");
    let [x, y, _, row] = rect(&h, "user-status");
    let (from, to) = (
        (x + 40.0, y + row / 2.0),
        (left + 20.0, top + height - 20.0),
    );
    let mut crossed = false;
    for step in 0..=20_u8 {
        let part = f32::from(step) / 20.0;
        let at = (
            from.0 + (to.0 - from.0) * part,
            from.1 + (to.1 - from.1) * part,
        );
        hover(&mut h, at.0, at.1);
        let [nx, ny, nw, nh] = rect(&h, "user-accounts");
        crossed |= at.0 > nx && at.0 < nx + nw && at.1 > ny && at.1 < ny + nh;
        assert!(has(&mut h, "user-status-menu"), "step {step}");
    }
    assert!(crossed, "the pointer never crossed the next row");
    h.rt.frame(0.5);
    assert!(has(&mut h, "user-status-menu"));
}

#[test]
fn a_submenu_without_room_opens_on_the_other_side() {
    let mut h = card();
    h.rt.core_mut().set_viewport((720.0, 600.0), 1.0);
    rest(&mut h, "user-status");
    rest(&mut h, "status-idle");
    let outer = rect(&h, "user-status-menu");
    let inner = rect(&h, "status-idle-menu");
    assert!(outer[0] > rect(&h, "user-status")[0]);
    assert!(
        inner[0] + inner[2] <= outer[0] + 20.0,
        "{inner:?} {outer:?}"
    );
}

#[test]
fn the_speech_bubble_edits_the_custom_status() {
    let words = "Writing a Discord client";
    let current = |h: &Harness| {
        let client = h.state().client().unwrap();
        client.snapshot.custom_status.clone()
    };
    let mut h = card();
    h.click("edit-custom-status");
    assert!(h.change(|state| state.custom_status_field().focused));
    assert_eq!(
        h.change(|state| state.custom_status_field().text.clone()),
        "Reading about lifetimes"
    );
    h.change(|state| state.custom_status_field().replace_text(words));
    press(&mut h, Key::Enter);
    assert!(has(&mut h, "user-card"));
    assert_eq!(current(&h).as_deref(), Some(words));
    h.frames_until(|rt| {
        let fake = rt.state.backend.replay.as_ref().unwrap();
        let shared = fake
            .sent()
            .iter()
            .any(|payload| payload["d"]["activities"][0]["state"] == words);
        shared && saved(rt)[0].custom_status.as_deref() == Some(words)
    });

    h.click("edit-custom-status");
    press(&mut h, Key::Text(" and more".into()));
    press(&mut h, Key::Escape);
    assert!(has(&mut h, "edit-custom-status"));
    assert_eq!(current(&h).as_deref(), Some(words));

    h.click("edit-custom-status");
    h.click("clear-custom-status");
    assert_eq!(current(&h), None);
    h.frames_until(|rt| saved(rt).last().unwrap().custom_status.is_none());
    assert_eq!(saved(&h.rt).len(), 2);
}

#[test]
fn a_status_ends_on_time_even_if_another_client_set_it() {
    let mut h = card();
    let settings = UserSettings {
        has_status: true,
        status: Some(Status::Dnd),
        status_expires_ms: Some(unix_ms() + 700),
        ..UserSettings::default()
    };
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.dispatch(
        "USER_SETTINGS_PROTO_UPDATE",
        json!({"partial": true, "settings": {"type": 1, "proto": settings.to_proto()}}),
    );
    h.frames_until(|rt| told(rt, "dnd"));
    assert!(saved(&h.rt).is_empty());
    h.frames_until(|rt| told(rt, "online") && !saved(rt).is_empty());
    let sent = saved(&h.rt);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].status, Some(Status::Online));
    assert_eq!(sent[0].status_expires_ms, None);
}

#[test]
fn a_bot_keeps_its_timed_status_here() {
    let mut recording = Recording::demo();
    for entry in &mut recording.entries {
        if let discidium_replay::Entry::GatewayReceived { payload } = entry
            && let Some(me) = payload.pointer_mut("/d/user")
        {
            me["bot"] = json!(true);
        }
    }
    let mut h = Harness::with(recording);
    h.frames_until(connected);
    h.change(|state| state.screen = Screen::Starting);
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.respond("GET", "/applications/@me", 200, json!({"flags": 0}));
    h.change(|state| state.sign_in(AccountKind::Bot, "bot".to_owned()));
    let ready = |rt: &mut Runtime<State>| {
        let client = rt.state.client();
        client.is_some_and(|client| client.connection == ConnectionState::Connected)
    };
    h.frames_until(ready);
    let hour = Duration::from_millis(HOUR_MS);
    h.change(|state| state.set_status(Status::Dnd, Some(hour)));
    h.frames_until(|rt| told(rt, "dnd"));
    assert!(saved(&h.rt).is_empty(), "bots have no settings to save");

    h.change(|state| state.sign_in(AccountKind::User, "person".to_owned()));
    h.frames_until(ready);
    let bot = h
        .state()
        .accounts()
        .into_iter()
        .find(|known| known.bot)
        .unwrap();
    h.change(|state| state.switch_account(bot.parked.unwrap()));
    h.frames_until(ready);
    h.frames_until(|rt| told(rt, "dnd"));
    let client = h.state().client().unwrap();
    let ends = client.session.cache().status_ends_ms().unwrap();
    assert!(ends > unix_ms() + HOUR_MS / 2);
}

#[test]
fn the_status_menu_can_pause_and_resume_automatic_dnd() {
    let mut h = card();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.change(|state| state.toggle_plugin(DND_IDLE));
    h.frames_until(|rt| told(rt, "dnd"));
    h.click("user-status");
    assert!(has(&mut h, "status-dnd-idle"));
    assert!(h.texts().contains(&"Automatic".to_owned()));
    rest(&mut h, "status-invisible");
    h.click("status-invisible-1");
    h.frames_until(|rt| told(rt, "invisible") && !saved(rt).is_empty());
    let settings = saved(&h.rt);
    assert_eq!(settings[0].status, Some(Status::Invisible));
    assert!(settings[0].status_expires_ms.is_some());
    assert!(!h.state().plugins.silences_notifications());
    assert!(h.state().settings.plugins[DND_IDLE].on);
    h.click("status-picker");
    h.click("user-status");
    h.click("status-dnd-idle");
    h.frames_until(|rt| told(rt, "dnd"));
    assert!(h.state().plugins.silences_notifications());
    assert_eq!(saved(&h.rt).len(), 1);
    h.change(|s| s.toggle_plugin(DND_IDLE));
    h.frames_until(|rt| told(rt, "invisible"));
    h.click("status-picker");
    h.click("user-status");
    assert!(!has(&mut h, "status-dnd-idle"));
}

fn grace(tab: Option<ProfileTab>) -> Harness {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let grace = UserId::new(1002);
    h.change(|state| match tab {
        Some(tab) => state.show_full_profile(grace, tab),
        None => state.open_profile(grace, Spot::default().into()),
    });
    h.frames_until(|rt| {
        rt.elements()
            .iter()
            .any(|element| element.text.as_deref() == Some("Night Drive"))
    });
    h.rt.frame(0.5);
    h.rt.frame(0.5);
    h
}

fn redraws(h: &mut Harness) -> usize {
    let second = unix_ms() / 1000 * 1000 + 5000;
    h.change_with_tx(|state, tx| state.client_mut().unwrap().tick_profile(false, second, tx));
    (1..=30)
        .filter(|tenth| {
            h.change_with_tx(|state, tx| {
                let client = state.client_mut().unwrap();
                client.tick_profile(false, second + tenth * 100, tx)
            })
        })
        .count()
}

#[test]
fn a_song_shows_how_far_it_is_and_links_to_spotify() {
    let h = grace(None);
    let texts = h.texts();
    for text in [
        "Listening to Spotify",
        "Night Drive",
        "The Compilers",
        "03:28",
    ] {
        assert!(texts.iter().any(|shown| shown == text), "{text} {texts:?}");
    }
    assert!(
        texts.iter().any(|text| text.starts_with("01:1")),
        "{texts:?}"
    );
    let link =
        h.rt.elements()
            .into_iter()
            .find(|element| element.role == "link");
    assert_eq!(
        link.unwrap().label.as_deref(),
        Some("Open Night Drive on Spotify")
    );
}

#[test]
fn a_short_profile_shows_game_then_music_without_hover_details() {
    let mut h = grace(None);
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.rt.frame(0.5);
    let game = "The Long Voyage Beyond the Edge of the Known World";
    let title = "The Last Train Through the Mountains at Midnight";
    let artists = "The Compilers; The Linkers; The Static Analyzers";
    let album = "After Hours Live at the Assembly Hall";
    let now = unix_ms();
    servers::fake(h.state()).dispatch(
        "PRESENCE_UPDATE",
        json!({
            "user": {"id": "1002"}, "status": "idle",
            "activities": [
                {"type": 4, "name": "Custom Status", "state": "Out at sea"},
                {
                    "type": 2, "name": "Spotify", "details": title, "state": artists,
                    "assets": {"large_image": "spotify:night", "large_text": album},
                    "sync_id": "3nIghtDr1veC0mp1lers22",
                    "timestamps": {"start": now, "end": now + 208_000}
                },
                {"type": 0, "name": game}
            ]
        }),
    );
    h.frames_until(|rt| rt.find("activity-1").is_some());
    h.rt.frame(0.5);
    assert!(h.rt.elements().iter().any(|el| {
        el.path.contains("profile-status/") && el.text.as_deref() == Some("Out at sea")
    }));
    let [_, top, _, height] = rect(&h, "activity-0");
    assert!(top + height <= rect(&h, "activity-1")[1]);
    let [x, y, _, height] = rect(&h, "profile-scroll");
    assert!(y + height <= rect(&h, "profile-message-box")[1]);
    let (_, before) = h.place("activity-0");
    h.rt.wheel(x + 20.0, y + 20.0, -120.0);
    h.rt.frame(0.5);
    assert!(h.place("activity-0").1 < before);
    for (index, value) in [(0, game), (1, title), (1, artists), (1, album)] {
        let path = format!("activity-{index}/");
        let line =
            h.rt.elements()
                .into_iter()
                .find(|el| el.path.contains(&path) && el.text.as_deref() == Some(value))
                .unwrap_or_else(|| panic!("missing {value}"));
        assert!(line.text_cut, "{value}");
        let [x, y, w, height] = line.visible;
        assert!(w > 0.0 && height > 0.0, "{value}");
        h.rt.pointer_move(x + w / 2.0, y + height / 2.0);
        for _ in 0..5 {
            h.rt.frame(0.2);
        }
        assert!(h.rt.help_tooltip().is_none(), "{value}");
    }
    assert_eq!(redraws(&mut h), 3);
    h.click("activity-title");
    h.click("activity-art");
    assert_eq!(
        h.rt.take_url_requests(),
        ["https://open.spotify.com/track/3nIghtDr1veC0mp1lers22"; 2]
    );
}

#[test]
fn a_song_moves_once_a_second_and_only_while_it_shows() {
    let mut h = grace(None);
    assert_eq!(redraws(&mut h), 3);
    let mut h = grace(Some(ProfileTab::Activity));
    assert_eq!(redraws(&mut h), 3);
    h.click("profile-tab-about");
    h.rt.frame(0.5);
    assert_eq!(redraws(&mut h), 0);
}

#[test]
fn my_activity_tab_keeps_the_song_when_my_game_ends() {
    let mut h = music::playing();
    let me = h.state().client().unwrap().snapshot.me.as_ref().unwrap().id;
    h.change(|s| {
        let game = json!({"application_id": "77", "name": "Stack", "executables": []});
        s.games
            .observe(serde_json::from_value(game).unwrap(), unix_ms());
        s.open_profile(me, Spot::default().into());
    });
    let both = |rt: &mut Runtime<State>| {
        let shown = rt.elements();
        [("activity-0/", "Stack"), ("activity-1/", "Night Drive")]
            .iter()
            .all(|(path, value)| {
                shown.iter().any(|el| {
                    !el.exiting && el.path.contains(path) && el.text.as_deref() == Some(*value)
                })
            })
    };
    h.frames_until(both);
    h.click("profile-picture");
    h.click("profile-tab-activity");
    h.frames_until(both);
    h.change(|s| s.games.observe(None, unix_ms()));
    h.frames_until(|rt| {
        rt.elements().iter().any(|el| {
            !el.exiting
                && el.path.contains("activity-0/")
                && el.text.as_deref() == Some("Night Drive")
        })
    });
    assert!(has(&mut h, "profile-pane-Activity"));
    assert_eq!(redraws(&mut h), 3);
    servers::fake(h.state()).dispatch(
        "SESSIONS_REPLACE",
        json!([{"session_id":"all","status":"online","activities":[]}]),
    );
    h.frames_until(|rt| rt.find("profile-pane-About").is_some());
    assert!(!has(&mut h, "profile-tab-activity"));
    assert_eq!(redraws(&mut h), 0);
}

fn status_recording(sessions: serde_json::Value, status: Option<Status>) -> Recording {
    let mut recording = Recording::demo();
    for entry in &mut recording.entries {
        if let discidium_replay::Entry::GatewayReceived { payload } = entry
            && payload["t"] == "READY"
        {
            let data = &mut payload["d"];
            data["session_id"] = json!("here");
            data["sessions"] = sessions.clone();
            data["user_settings_proto"] = json!(
                UserSettings {
                    has_status: true,
                    status,
                    custom_status: Some("still here".to_owned()),
                    ..UserSettings::default()
                }
                .to_proto()
            );
        }
    }
    recording
}

fn with_status_sessions(sessions: serde_json::Value, status: Option<Status>) -> Harness {
    Harness::with(status_recording(sessions, status))
}

fn first_report(h: &mut Harness) -> serde_json::Value {
    h.frames_until(|rt| {
        rt.state
            .backend
            .replay
            .as_ref()
            .unwrap()
            .sent()
            .iter()
            .any(|payload| payload["op"] == 3)
    });
    h.state()
        .backend
        .replay
        .as_ref()
        .unwrap()
        .sent()
        .into_iter()
        .find(|payload| payload["op"] == 3)
        .unwrap()["d"]
        .clone()
}

#[test]
fn the_first_activity_uses_the_saved_status_instead_of_a_stale_session_status() {
    let mut h = with_status_sessions(
        json!([
            {"session_id":"desktop", "status":"online"},
            {"session_id":"here", "status":"dnd"}
        ]),
        Some(Status::Online),
    );
    let first = first_report(&mut h);
    assert_eq!(first["status"], "online");
    assert_eq!(first["activities"][0]["state"], "still here");
    assert!(saved(&h.rt).is_empty());
}

#[test]
fn another_session_is_not_used_as_our_own_status() {
    let mut h = with_status_sessions(
        json!([
            {"session_id":"desktop", "status":"dnd"},
            {"session_id":"all", "status":"dnd"}
        ]),
        None,
    );
    h.frames_until(connected);
    assert_eq!(
        h.state().client().unwrap().session.presence().status,
        Status::Unknown
    );
    assert!(saved(&h.rt).is_empty());
    h.change(|s| s.set_status(Status::Invisible, None));
    assert_eq!(first_report(&mut h)["status"], "invisible");
}

#[test]
fn an_invisible_session_does_not_announce_itself_as_online() {
    let mut h = with_status_sessions(
        json!([
            {"session_id":"desktop", "status":"online"},
            {"session_id":"here", "status":"offline"}
        ]),
        None,
    );
    assert_eq!(first_report(&mut h)["status"], "invisible");
    assert!(saved(&h.rt).is_empty());
}

#[test]
fn a_plugin_chosen_login_status_does_not_become_the_account_default() {
    let dir = tempfile::tempdir().unwrap();
    let store = crate::settings::Store::at(dir.path().join("settings.json"));
    let mut settings = Settings::default();
    settings.plugins.entry(DND_IDLE.to_owned()).or_default().on = true;
    store.save(&settings);
    let recording = status_recording(
        json!([
            {"session_id":"here", "status":"dnd", "client_info":{"client":"web"}},
            {"session_id":"desktop", "status":"online", "client_info":{"client":"desktop"}}
        ]),
        None,
    );
    let mut h = Harness::build_with(recording, None, None, store, Pictures::Off);
    assert_eq!(first_report(&mut h)["status"], "dnd");
    h.change(|s| s.toggle_plugin(DND_IDLE));
    h.frames_until(|rt| told(rt, "online"));
    assert!(saved(&h.rt).is_empty());
}

#[test]
fn my_card_distinguishes_this_session_from_the_public_status() {
    let mut h = with_status_sessions(
        json!([
            {"session_id":"all", "status":"online", "client_info":{"client":"unknown"}},
            {"session_id":"here", "status":"dnd", "client_info":{"client":"web"}},
            {"session_id":"other", "status":"online", "client_info":{"client":"desktop"}}
        ]),
        Some(Status::Dnd),
    );
    h.frames_until(connected);
    h.change(|s| s.change_settings(|settings| settings.platform_indicators = true));
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("member-1000").is_some());
    h.click("status-picker");
    let icon = |rt: &Runtime<State>, name: &str| {
        rt.elements().iter().any(|element| {
            !element.exiting
                && element.path.contains("user-card/")
                && element.accessible_name.as_deref() == Some(name)
        })
    };
    h.frames_until(|rt| icon(rt, "Desktop: Online") && icon(rt, "Web: Do Not Disturb"));
    assert!(h.texts().iter().any(|text| text == "Others see: Online"));
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "SESSIONS_REPLACE",
        json!([
            {"session_id":"here","status":"dnd","client_info":{"client":"web"}}
        ]),
    );
    h.frames_until(|rt| !icon(rt, "Desktop: Online"));
    assert!(icon(&h.rt, "Web: Do Not Disturb"));
    assert!(!h.texts().iter().any(|text| text == "Others see: Online"));
    assert_eq!(
        h.state().client().unwrap().session.presence().status,
        Status::Dnd
    );
    assert!(saved(&h.rt).is_empty());
}

#[test]
fn a_combined_status_does_not_hide_when_the_local_status_ends() {
    let mut h = with_status_sessions(
        json!([
            {"session_id":"here","status":"online"},
            {"session_id":"all","status":"invisible"}
        ]),
        Some(Status::Online),
    );
    h.frames_until(connected);
    h.change(|s| s.set_status(Status::Dnd, Some(Duration::from_mins(60))));
    h.click("status-picker");
    let shown = h.texts();
    assert!(shown.iter().any(|text| text == "Others see: Offline"));
    assert!(shown.iter().any(|text| text.starts_with("Until ")));
}
