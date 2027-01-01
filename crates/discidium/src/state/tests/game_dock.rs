use super::*;

const ICON: &str = "/applications/77/rpc";

fn running_game(sharing: bool) -> Harness {
    let executables: Vec<serde_json::Value> = ["linux", "darwin", "win32"]
        .iter()
        .map(|os| json!({"name": "test-game", "os": os}))
        .collect();
    let mut recording = Recording::demo();
    recording.entries.push(discidium_replay::Entry::Http {
        method: "GET".to_owned(),
        path: "/detectables/games-v1.json".to_owned(),
        request: None,
        status: 200,
        response: serde_json::json!([{
            "id": "77", "name": "Stack",
            "executables": executables,
        }]),
    });
    let mut h = Harness::build_with(
        recording,
        None,
        None,
        crate::settings::Store::default(),
        Pictures::MadeUp,
    );
    h.state().backend.replay.as_ref().unwrap().respond(
        "GET",
        ICON,
        200,
        json!({"id":"77", "icon":"abcde0123456789fabcde0123456789f"}),
    );
    h.change(|s| {
        s.settings.share_games = sharing;
        s.backend.detect_game = |games| games.first().cloned();
    });
    h.frames_until(|rt| rt.find("game-strip").is_some());
    h
}

fn sharing(rt: &Runtime<State>) -> Option<bool> {
    let sent = rt.state.backend.replay.as_ref()?.sent();
    let presence = sent.iter().rev().find(|payload| payload["op"] == 3)?;
    let activities = presence["d"]["activities"].as_array()?;
    Some(
        activities
            .iter()
            .any(|activity| activity["name"] == "Stack"),
    )
}

fn shown_as_shared(h: &Harness) -> bool {
    h.rt.elements().iter().any(|element| {
        element.key.as_deref() == Some("share-game-activity")
            && element.help.as_deref() == Some("Stop sharing game activity")
    })
}

#[test]
fn shares_the_running_game_until_turned_off() {
    let mut h = running_game(true);
    h.frames_until(|rt| sharing(rt) == Some(true));
    assert!(h.rt.find("game-activity").is_none());
    let status = h
        .state()
        .client()
        .unwrap()
        .snapshot
        .custom_status
        .as_deref()
        .unwrap();
    assert!(
        h.rt.elements().iter().any(|e| {
            e.key.as_deref() == Some("connection") && e.text.as_deref() == Some(status)
        })
    );
    assert!(
        h.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Playing Stack"))
    );
    h.change(|state| state.change_settings(|settings| settings.game_button = true));
    h.click("open-settings");
    h.click("close-settings");
    h.click("game-activity");
    h.frames_until(|rt| sharing(rt) == Some(false));
    assert!(h.rt.find("game-strip").is_some());
    assert!(!shown_as_shared(&h));
}

#[test]
fn counts_the_time_played_whether_or_not_it_is_shared() {
    let mut h = running_game(true);
    let game = h.state().games.playing().map(|(game, _)| game.clone());
    for sharing in [true, false] {
        let game = game.clone();
        h.change(move |s| {
            s.settings.share_games = sharing;
            s.receive(Inbox::RunningGame(None));
            s.receive(Inbox::RunningGame(game));
        });
        h.rt.frame(0.0);
        assert_eq!(h.state().games.clock().get().to_string(), "0:00 elapsed");
        h.frames_until(|rt| rt.state.games.clock().get().to_string() == "0:01 elapsed");
        assert!(area(&h, "game-time").unwrap()[2] > 0.0);
        assert_eq!(shown_as_shared(&h), sharing);
    }
}

#[test]
fn private_detection_stays_local_until_sharing_is_enabled() {
    let mut h = running_game(false);
    let me = h.state().client().unwrap().snapshot.me.as_ref().unwrap().id;
    h.change(|s| s.open_profile(me, Spot::default().into()));
    h.frames_until(|rt| rt.find("profile").is_some());
    let names =
        h.rt.elements()
            .into_iter()
            .filter(|element| !element.exiting && element.text.as_deref() == Some("Stack"))
            .collect::<Vec<_>>();
    assert_eq!(names.len(), 1);
    assert!(names[0].path.contains("game-strip/"));
    assert!(!shown_as_shared(&h));
    let sent = h.state().backend.replay.as_ref().unwrap().sent();
    assert!(
        sent.iter()
            .all(|payload| !payload.to_string().contains("Stack"))
    );
    assert!(posted(&h.rt, "GET", ICON).is_empty());
    h.change(State::close_profile);
    h.click("share-game-activity");
    h.frames_until(|rt| {
        sharing(rt) == Some(true) && rt.state.images.game_icon(Id::new(77)).is_some()
    });
    assert_eq!(posted(&h.rt, "GET", ICON).len(), 1);
    assert!(shown_as_shared(&h));
    h.click("share-game-activity");
    h.frames_until(|rt| sharing(rt) == Some(false));
    h.change(|s| s.receive(Inbox::RunningGame(None)));
    h.frames_until(|rt| rt.find("game-strip").is_none());
}

#[test]
fn a_game_fits_above_voice_and_account_controls_in_the_smallest_window() {
    let mut h = voice::in_lounge();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.change(|s| {
        s.settings.sidebar_width = 180;
        s.settings.game_button = true;
        let game = json!({"application_id": "77", "name": "A long game name ".repeat(8), "executables": []});
        s.receive(Inbox::RunningGame(serde_json::from_value(game).unwrap()));
    });
    h.rt.frame(1.0);
    let [_, game, _, height] = area(&h, "game-strip").unwrap();
    let [_, call, _, voice] = area(&h, "call-strip").unwrap();
    let [_, account, _, panel] = area(&h, "panel-line").unwrap();
    assert!(
        game > 0.0 && game + height <= call && call + voice <= account && account + panel <= 480.0
    );
    let muted = h.state().settings.voice.muted;
    h.click("toggle-microphone");
    assert_ne!(h.state().settings.voice.muted, muted);
    h.click("status-picker");
    h.frames_until(|rt| rt.find("edit-profile").is_some());
    h.change(State::close_user_card);
    h.click("leave-call");
    h.frames_until(|rt| rt.find("call-strip").is_none());
    assert!(h.rt.find("game-strip").is_some());
}
