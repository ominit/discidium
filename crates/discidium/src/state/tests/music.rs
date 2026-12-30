use super::*;
use discidium_core::Middleware;
use discidium_plugin::music::{Command, Controller, Controls, Repeat, Track};
use discidium_plugin::{About, Host, Plugin, Values};

fn sessions(h: &Harness, activities: serde_json::Value) {
    servers::fake(h.state()).dispatch(
        "SESSIONS_REPLACE",
        json!([{"session_id":"all","status":"online","activities":activities}]),
    );
}

pub(super) fn playing() -> Harness {
    let mut h = Harness::with_pictures();
    h.frames_until(connected);
    assert!(h.rt.find("music-player").is_none());
    let now = unix_ms();
    sessions(
        &h,
        json!([{
            "type":2,"name":"Spotify","details":"Night Drive","state":"The Compilers",
            "assets":{"large_image":"spotify:ab12","large_text":"After Hours"},
            "timestamps":{"start":now-73000,"end":now+135000},
            "party":{"id":"spotify:1000"}, "sync_id":"3nIghtDr1veC0mp1lers22"
        }]),
    );
    h.frames_until(|rt| rt.find("music-progress").is_some());
    h
}

#[test]
fn linked_activity_is_visible_by_default_without_controls_and_clears_when_listening_stops() {
    let mut h = playing();
    assert!(h.state().settings.show_music);
    assert!(h.state().plugins.is_idle());
    let texts = h.texts();
    for word in ["Night Drive", "The Compilers", "After Hours", "03:28"] {
        assert!(texts.iter().any(|s| s == word), "{texts:?}");
    }
    h.point_at("music-track");
    assert!(h.rt.find("music-controls").is_none());
    assert!(h.rt.find("music-seek").is_none());
    assert!(h.rt.find("music-open").is_some());
    sessions(&h, json!([]));
    h.frames_until(|rt| rt.find("music-player").is_none());
    assert!(!h.state().music.hovered);
}

#[test]
fn another_player_can_show_a_track_without_a_link_or_duration() {
    let mut h = playing();
    sessions(&h, json!([{"type":2,"name":"Radio","details":"Late Show"}]));
    h.frames_until(|rt| rt.find("music-player").is_some() && rt.find("music-progress").is_none());
    assert!(h.rt.find("music-open").is_none());
    assert!(h.texts().iter().any(|s| s == "Late Show"));
    h.click("open-settings");
    h.click("settings-activity");
    h.click("show-music");
    h.click("close-settings");
    assert!(!h.state().settings.show_music);
    h.frames_until(|rt| rt.find("music-player").is_none());
    assert!(h.state().music.track.is_none());
}

struct TestPlayer {
    about: About,
    sent: Sender<Command>,
    next: bool,
}

impl Middleware for TestPlayer {
    fn name(&self) -> &str {
        &self.about.name
    }
}

impl Plugin for TestPlayer {
    fn about(&self) -> &About {
        &self.about
    }

    fn start(&self, _: Host, _: &Values) {}
    fn stop(&self) {}
    fn configure(&self, _: &Values) {}

    fn player(&self) -> Option<&dyn Controller> {
        Some(self)
    }
}

impl Controller for TestPlayer {
    fn controls(&self, track: Track<'_>) -> Option<Controls> {
        (track.title == "Night Drive").then_some(Controls {
            playing: Some(true),
            previous: true,
            next: self.next,
            seek: true,
            shuffle: Some(false),
            repeat: Some(Repeat::Off),
        })
    }

    fn send(&self, _: Track<'_>, command: Command) {
        self.sent.send(command).unwrap();
    }
}

pub(super) fn with_controls(h: &mut Harness, next: bool) -> Receiver<Command> {
    let (sent, received) = channel();
    let plugin = Arc::new(TestPlayer {
        about: About {
            name: "Test player".to_owned(),
            description: String::new(),
            author: None,
            version: None,
            reach: Vec::new(),
            settings: Vec::new(),
        },
        sent,
        next,
    });
    h.change(|s| {
        s.plugins = Plugins::new(
            [("test-player", plugin as Arc<dyn Plugin>)],
            None,
            Arc::new(|_| {}),
        );
        s.toggle_plugin("test-player");
    });
    received
}

#[test]
fn only_a_matching_running_provider_can_receive_playback_commands() {
    let mut h = playing();
    let received = with_controls(&mut h, false);
    let (target, _) = h.state().music.controls(&h.state().plugins).unwrap();
    assert!(h.rt.find("music-controls").is_none());
    h.point_at("music-track");
    h.click("music-next");
    assert!(received.try_recv().is_err());
    h.click("music-pause");
    h.click("music-shuffle");
    h.click("music-repeat");
    h.click("music-seek");
    assert_eq!(received.try_recv().unwrap(), Command::Pause);
    assert_eq!(received.try_recv().unwrap(), Command::Shuffle(true));
    assert_eq!(received.try_recv().unwrap(), Command::Repeat(Repeat::All));
    assert!(matches!(
        received.try_recv(),
        Ok(Command::Seek(103_000..=105_000))
    ));
    target.send(h.state(), Command::Next);
    target.send(h.state(), Command::Seek(208_001));
    h.change(|s| s.toggle_plugin("test-player"));
    h.frames_until(|rt| rt.find("music-controls").is_none());
    assert!(h.rt.find("music-track").is_some());
    h.change(|s| s.toggle_plugin("test-player"));
    target.send(h.state(), Command::Previous);
    let (new_target, _) = h.state().music.controls(&h.state().plugins).unwrap();
    sessions(&h, json!([{"type":2,"name":"Radio","details":"Late Show"}]));
    h.frames_until(|rt| rt.find("music-open").is_none());
    new_target.send(h.state(), Command::Pause);
    assert!(received.try_recv().is_err());
}

#[test]
fn previous_and_next_flank_pause_and_skip_in_the_right_direction() {
    let mut h = playing();
    let received = with_controls(&mut h, true);
    h.change(|s| s.change_settings(|settings| settings.sidebar_width = 180));
    h.point_at("music-track");
    h.rt.frame(0.5);
    let (previous, _) = h.place("music-previous");
    let (pause, _) = h.place("music-pause");
    let (next, _) = h.place("music-next");
    assert!(previous < pause && pause < next);
    assert!((pause - previous - (next - pause)).abs() < 1.0);
    let [x, _, w, _] = area(&h, "music-player").unwrap();
    let [left, ..] = area(&h, "music-shuffle").unwrap();
    let [right, _, button, _] = area(&h, "music-repeat").unwrap();
    assert!(x <= left && right + button <= x + w);
    h.click("music-previous");
    h.click("music-next");
    assert_eq!(received.try_recv().unwrap(), Command::Previous);
    assert_eq!(received.try_recv().unwrap(), Command::Next);
}

pub(super) fn listening_friend() -> Harness {
    let mut h = Harness::demo();
    h.frames_until(|rt| rt.find("friend-1001").is_some());
    h.change(|s| s.change_settings(|settings| settings.platform_indicators = true));
    let fake = servers::fake(h.state());
    fake.dispatch(
        "PRESENCE_UPDATE",
        json!({
            "user":{"id":"1002"}, "status":"dnd", "client_status":{"desktop":"dnd"},
            "activities":[]
        }),
    );
    fake.dispatch("PRESENCE_UPDATE", json!({
        "user":{"id":"1001"}, "status":"online", "client_status":{"desktop":"online"},
        "activities":[{"type":2,"name":"Spotify","details":"Night Drive","state":"The Compilers",
            "assets":{"large_text":"After Hours","large_image":"spotify:night"}}]
    }));
    h.frames_until(|rt| {
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.path.contains("friend-1001/")
                && e.text.as_deref() == Some("The Compilers")
        })
    });
    h.rt.frame(0.5);
    h
}

#[test]
fn friends_dms_and_members_show_the_artist_with_a_green_note_without_a_tooltip() {
    let mut h = listening_friend();
    let check = |h: &mut Harness, row: &str| {
        let elements = h.rt.elements();
        let line = elements
            .iter()
            .find(|e| {
                !e.exiting
                    && e.path.contains(row)
                    && e.accessible_name.as_deref() == Some("Listening to The Compilers")
            })
            .unwrap_or_else(|| panic!("missing song in {row}"));
        let shown = |e: &&rune::ElementInfo| !e.exiting && e.path.starts_with(&line.path);
        assert!(
            elements
                .iter()
                .filter(shown)
                .any(|e| e.text.as_deref() == Some("The Compilers") && !e.text_cut)
        );
        assert!(elements.iter().filter(shown).any(|e| e.role == "icon"
            && e.visible[2] >= 14.0
            && e.text_color == Some(crate::palette::Palette::dark().online)));
        let [x, y, _, height] = line.rect;
        h.rt.pointer_move(x + 8.0, y + height / 2.0);
        for _ in 0..5 {
            h.rt.frame(0.2);
        }
        assert_eq!(h.rt.help_tooltip().map(|(text, _)| text), None, "{row}");
    };
    check(&mut h, "friend-1001/");
    check(&mut h, "channel-5000/");
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("member-1001").is_some());
    h.rt.frame(0.5);
    check(&mut h, "member-1001/");
}

pub(super) fn start_game(h: &mut Harness) {
    servers::fake(h.state()).dispatch(
        "PRESENCE_UPDATE",
        json!({
            "user":{"id":"1001"}, "status":"online", "client_status":{"desktop":"online"},
            "activities":[
                {"type":4, "name":"Custom Status", "state":"tea first"},
                {"type":2,"name":"Spotify","details":"Night Drive","state":"The Compilers",
                    "assets":{"large_text":"After Hours","large_image":"spotify:night"}},
                {"type":0,"name":"Celeste","details":"Chapter 3"}
            ]
        }),
    );
    h.frames_until(|rt| {
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.path.contains("friend-1001/")
                && e.text.as_deref() == Some("Celeste • tea first")
        })
    });
    h.rt.frame(0.5);
}

#[test]
fn a_game_replaces_the_artist_in_compact_rows_but_not_the_active_card() {
    let mut h = listening_friend();
    start_game(&mut h);
    let check = |h: &mut Harness, row: &str| {
        let elements = h.rt.elements();
        let [x, y, _, height] = elements
            .iter()
            .find(|e| !e.exiting && e.path.contains(row) && e.text.as_deref() == Some("Celeste"))
            .unwrap()
            .rect;
        h.rt.pointer_move(x + 6.0, y + height / 2.0);
        for _ in 0..5 {
            h.rt.frame(0.2);
        }
        assert!(h.rt.help_tooltip().is_none());
    };
    check(&mut h, "channel-5000/");
    let card = h.rt.elements();
    for detail in ["Celeste", "Night Drive", "The Compilers"] {
        assert!(
            card.iter().any(|e| !e.exiting
                && e.path.contains("active-1001/")
                && e.text.as_deref() == Some(detail)),
            "missing {detail}"
        );
    }
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("member-1001").is_some());
    h.rt.frame(0.5);
    check(&mut h, "member-1001/");
}
