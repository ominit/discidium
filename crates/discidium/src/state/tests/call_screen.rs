use discidium_audio::DeviceInfo;
use discidium_core::Feed;
use discidium_core::model::UserId;
use discidium_core::voice::Status;

use super::*;
use crate::state::stage::Showing;

const LOUNGE: ChannelId = ChannelId::new(2201);
const ME: UserId = UserId::new(1000);
const GRACE: UserId = UserId::new(1002);

fn fake(h: &Harness) -> &FakeDiscord {
    h.state().backend.replay.as_ref().unwrap()
}

fn in_server() -> Harness {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h
}

fn is_connected(rt: &Runtime<State>) -> bool {
    rt.state
        .call_here()
        .is_some_and(|call| call.status == Status::Connected)
}

fn in_lounge() -> Harness {
    let mut h = in_server();
    h.click("channel-2201");
    h.frames_until(|rt| is_connected(rt) && rt.find("tile-camera-1000").is_some());
    h.rt.frame(0.0);
    h
}

fn leaves(h: &mut Harness, user: &str) {
    fake(h).dispatch(
        "VOICE_STATE_UPDATE",
        json!({"guild_id": "2000", "channel_id": null, "user_id": user, "session_id": "gone"}),
    );
    let key = format!("voice-2201-{user}");
    h.frames_until(|rt| rt.find(&key).is_none());
}

fn arrives(h: &mut Harness, id: &str) {
    fake(h).dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": id, "channel_id": "2201", "content": "over here", "timestamp": "",
            "author": {"id": "1002", "username": "grace"},
        }),
    );
    h.frames_until(|rt| {
        let cache = rt.state.client().unwrap().session.cache();
        cache.is_unread(cache.channel(LOUNGE).unwrap())
    });
    h.rt.frame(0.0);
}

fn key(h: &mut Harness, key: Key) {
    h.rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
}

fn opacity(h: &Harness, key: &str) -> f32 {
    let elements = h.rt.elements();
    let element = elements
        .iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some(key));
    element.map_or(0.0, |element| element.opacity)
}

fn words_in(h: &Harness, key: &str) -> Vec<String> {
    let inside = format!("{key}/");
    let elements = h.rt.elements().into_iter();
    elements
        .filter(|element| !element.exiting && element.path.contains(&inside))
        .filter_map(|element| element.text)
        .collect()
}

fn rest(h: &mut Harness, seconds: u8) {
    for _ in 0..seconds {
        h.rt.frame(1.0);
    }
}

fn point_at_stage(h: &mut Harness, off: f32) {
    let [x, y, width, height] = area(h, "stage").unwrap();
    h.rt.pointer_move(x + width / 2.0 + off, y + height / 2.0);
    h.rt.frame(0.0);
}

#[test]
fn stage_controls_line_up_and_only_show_a_background_on_hover() {
    let display = super::broadcast::display()
        .picker_kind(rune::ScreenPickerKind::SystemOwned)
        .system_picker_choice("window:1");
    let _guard = display.install();
    let mut h = in_lounge();
    h.click("stage-screen");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    h.click("capture-start");
    point_at_stage(&mut h, 0.0);
    rest(&mut h, 1);

    let center = h.place("stage-controls").1;
    let elements = h.rt.elements();
    for key in [
        "stage-microphone",
        "stage-choose-microphone",
        "stage-headphones",
        "stage-choose-speakers",
        "stage-camera",
        "stage-screen",
    ] {
        let button = elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap();
        let icon = elements
            .iter()
            .find(|e| e.role == "icon" && e.path.starts_with(&button.path))
            .unwrap();
        assert_eq!(button.effective_fill, None, "{key}");
        assert_eq!(h.place(key).1, center, "{key}");
        let [_, y, _, height] = icon.rect;
        assert_eq!(y + height / 2.0, center, "{key} icon");
        if key == "stage-screen" {
            assert_eq!(icon.text_color, Some(crate::view::palette().online_text));
        }
    }

    for key in ["stage-camera", "stage-screen"] {
        h.point_at(key);
        h.rt.frame(0.5);
        assert!(h.rt.elements().iter().any(|e| {
            !e.exiting && e.key.as_deref() == Some(key) && e.effective_fill.is_some()
        }));
    }
}

#[test]
fn the_controls_fade_when_the_pointer_rests_and_only_muted_icons_stay() {
    let mut h = in_lounge();
    point_at_stage(&mut h, 0.0);
    rest(&mut h, 1);
    assert!(opacity(&h, "stage-controls") > 0.9);
    assert!(opacity(&h, "stage-header") > 0.9);
    assert_eq!(words_in(&h, "name-camera-1001"), ["Ada"]);

    rest(&mut h, 5);
    assert!(opacity(&h, "stage-controls") < 0.1);
    assert!(opacity(&h, "stage-header") < 0.1);
    assert!(opacity(&h, "name-camera-1001") > 0.9, "Ada is muted");
    assert!(words_in(&h, "name-camera-1001").is_empty());
    assert!(opacity(&h, "name-camera-1000") < 0.1, "nothing to show");

    point_at_stage(&mut h, 20.0);
    rest(&mut h, 1);
    assert!(opacity(&h, "stage-controls") > 0.9);
    assert_eq!(words_in(&h, "name-camera-1001"), ["Ada"]);
}

#[test]
fn moving_the_pointer_keeps_the_controls() {
    let mut h = in_lounge();
    for step in 0..4_u8 {
        point_at_stage(&mut h, 10.0 * f32::from(step));
        rest(&mut h, 2);
    }
    assert!(h.state().call_screen.is_awake());
    let (x, y) = h.rt.find("channel-2101").unwrap();
    h.rt.pointer_move(x, y);
    h.rt.frame(0.0);
    rest(&mut h, 1);
    assert!(!h.state().call_screen.is_awake(), "the pointer left");
}

#[test]
fn pressing_a_dark_screen_only_brings_the_controls_back() {
    let mut h = in_lounge();
    rest(&mut h, 5);
    let (x, y) = h.rt.find("stage-leave").unwrap();
    h.rt.pointer_down(x, y);
    h.rt.pointer_up(x, y);
    h.rt.frame(0.0);
    assert!(h.state().call().is_some());
    assert!(h.state().call_screen.is_awake());
    h.click("stage-leave");
    assert!(h.state().call().is_none());
}

#[test]
fn choosing_a_device_on_the_call_screen_keeps_the_controls() {
    let mut h = in_lounge();
    h.change(|state| {
        state.voice.devices.inputs = vec![DeviceInfo {
            id: "usb".to_owned(),
            name: "USB microphone".to_owned(),
        }];
    });
    h.click("stage-choose-microphone");
    rest(&mut h, 6);
    assert!(h.state().call_screen.is_awake());
    h.click("use-microphone-device-usb");
    assert_eq!(h.state().settings.voice.input.as_deref(), Some("usb"));
    assert!(h.rt.find("device-menu").is_none());
    rest(&mut h, 6);
    assert!(!h.state().call_screen.is_awake());
}

#[test]
fn right_clicking_the_microphone_or_headphones_opens_their_devices() {
    let mut h = in_server();
    h.change(|state| {
        state.voice.devices.outputs = vec![DeviceInfo {
            id: "default".to_owned(),
            name: "Screen".to_owned(),
        }];
    });
    h.right_click("toggle-headphones");
    assert!(h.rt.find("use-speakers-device-default").is_some());
    key(&mut h, Key::Escape);
    assert!(h.rt.find("device-menu").is_none());
    assert_eq!(h.state().settings.voice.output, None);
    h.right_click("toggle-headphones");
    h.click("use-speakers-device-default");
    assert_eq!(h.state().settings.voice.output.as_deref(), Some("default"));
    h.right_click("toggle-headphones");
    h.click("use-speakers-default");
    assert_eq!(h.state().settings.voice.output, None);
    h.right_click("toggle-microphone");
    h.click("device-settings");
    let page = h.state().client().unwrap().settings;
    assert_eq!(page, Some(SettingsPage::Voice));
    h.click("output-device-default");
    assert_eq!(h.state().settings.voice.output.as_deref(), Some("default"));
    h.click("output-default");
    assert_eq!(h.state().settings.voice.output, None);
}

#[test]
fn everyone_gets_a_tile_of_the_same_size_inside_the_screen() {
    let mut h = in_lounge();
    for (width, height) in [(1600.0, 900.0), (1200.0, 760.0), (720.0, 480.0)] {
        h.rt.set_viewport((width, height), 1.0);
        rest(&mut h, 3);
        let [left, top, wide, tall] = area(&h, "stage").unwrap();
        let tiles: Vec<[f32; 4]> = ["camera-1000", "camera-1001", "camera-1002", "stream-1002"]
            .iter()
            .map(|feed| area(&h, &format!("tile-{feed}")).unwrap())
            .collect();
        for [x, y, w, t] in &tiles {
            assert_eq!([*w, *t], [tiles[0][2], tiles[0][3]]);
            assert!(*x >= left && x + w <= left + wide + 0.5, "at {width}");
            assert!(*y >= top && y + t <= top + tall + 0.5, "at {width}");
        }
        let [_, bar, ..] = area(&h, "stage-controls").unwrap();
        let lowest = tiles.iter().map(|[_, y, _, t]| y + t).fold(0.0, f32::max);
        assert!(lowest <= bar + 0.5, "the bar covers a tile at {width}");
    }
}

#[test]
fn a_running_stream_is_offered_in_its_own_tile() {
    let mut h = in_lounge();
    let offered = |h: &Harness| {
        let scene = h.state().scene().unwrap();
        let mut tiles = scene.tiles.iter();
        tiles.any(|tile| tile.feed == Feed::Stream(GRACE) && tile.showing == Showing::Offered)
    };
    assert!(offered(&h));
    let first = |h: &Harness| h.state().scene().unwrap().tiles[0].feed;
    assert_eq!(first(&h), Feed::Stream(GRACE), "streams come first");
    h.click("watch-1002");
    h.frames_until(|rt| rt.state.is_watching(GRACE));
    assert!(!offered(&h));
}

#[test]
fn a_ring_shows_who_is_talking() {
    let mut h = in_lounge();
    let label = |h: &Harness| {
        let elements = h.rt.elements();
        let tile = elements
            .into_iter()
            .find(|element| element.key.as_deref() == Some("tile-camera-1000"));
        tile.and_then(|element| element.label).unwrap()
    };
    assert!(!label(&h).contains("talking"));
    h.change(|state| state.voice.talking.insert(ME));
    h.rt.frame(0.0);
    assert!(label(&h).contains("talking"));
    assert!(area(&h, "talking-1000").is_some());
    assert!(area(&h, "talking-1002").is_none());
}

#[test]
fn chat_starts_closed_and_opens_beside_the_call() {
    let mut h = in_lounge();
    let history = "/channels/2201/messages?limit=50";
    assert!(h.rt.find("chat-panel").is_none());
    assert!(posted(&h.rt, "GET", history).is_empty());

    h.click("toggle-chat");
    h.frames_until(|rt| rt.find("composer-box").is_some());
    h.frames_until(|rt| posted(rt, "GET", history).len() == 1);
    rest(&mut h, 2);
    let [_, stage_top, stage_width, _] = area(&h, "stage").unwrap();
    let [left, top, ..] = area(&h, "chat-panel").unwrap();
    let [stage_left, ..] = area(&h, "stage").unwrap();
    assert!(
        (stage_left + stage_width - left).abs() < 1.0,
        "side by side"
    );
    assert!((stage_top - top).abs() < 1.0);

    h.click("close-chat");
    assert!(h.rt.find("chat-panel").is_none());

    h.rt.update(|_, tx| tx.focus("toggle-chat", true));
    h.rt.frame(0.0);
    key(&mut h, Key::Enter);
    h.frames_until(|rt| rt.find("chat-panel").is_some());
    h.click("close-chat");
    h.click("toggle-chat");
    key(&mut h, Key::Escape);
    assert!(h.rt.find("chat-panel").is_none());
    assert!(h.state().call().is_some());
}

#[test]
fn in_a_narrow_window_chat_replaces_the_call() {
    let mut h = in_lounge();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    rest(&mut h, 1);
    let camera = Feed::Camera(UserId::new(1001));
    h.frames_until(|rt| rt.state.picture(camera).is_some());
    h.click("toggle-chat");
    rest(&mut h, 1);
    assert!(h.rt.find("stage").is_none());
    assert!(h.rt.find("composer-box").is_some());
    h.frames_until(|rt| rt.state.picture(camera).is_none());
    h.click("close-chat");
    assert!(h.rt.find("stage").is_some());
    h.frames_until(|rt| rt.state.picture(camera).is_some());
}

#[test]
fn messages_stay_unread_until_the_chat_is_open() {
    let mut h = in_lounge();
    h.change(|state| {
        state.last_input = Some(Instant::now());
        state.scrolled_to_bottom(true);
    });
    let unread = |rt: &Runtime<State>| {
        let cache = rt.state.client().unwrap().session.cache();
        cache.is_unread(cache.channel(LOUNGE).unwrap())
    };
    assert!(h.rt.find("chat-unread").is_none());
    arrives(&mut h, "9001");
    rest(&mut h, 2);
    assert!(unread(&h.rt));
    assert!(h.rt.find("chat-unread").is_some());

    h.click("toggle-chat");
    h.frames_until(|rt| !unread(rt));
    assert!(h.rt.find("chat-unread").is_none());
    h.click("toggle-chat");
    arrives(&mut h, "9002");
    assert!(h.rt.find("chat-unread").is_some());
}

#[test]
fn a_notification_opens_the_chat_it_is_about() {
    let mut h = in_server();
    let session = h.state().client().unwrap().session.id();
    h.change(|state| {
        state.receive(Inbox::OpenChannel {
            session,
            channel: LOUNGE,
            activation: None,
        });
    });
    h.frames_until(|rt| rt.find("chat-panel").is_some());
    assert!(h.state().call().is_none());
}

#[test]
fn an_empty_voice_channel_says_so_before_joining() {
    let mut h = in_server();
    let said = |h: &Harness, words: &str| h.texts().iter().any(|text| text == words);
    h.change(|state| state.select_channel(LOUNGE));
    h.rt.frame(0.0);
    assert!(said(&h, "Grace and Ada are currently in voice"));
    assert!(h.rt.find("caller-1002").is_some());
    assert!(h.rt.find("toggle-chat").is_some());
    leaves(&mut h, "1001");
    leaves(&mut h, "1002");
    h.rt.frame(0.0);
    assert!(said(&h, "No one is currently in voice"));
    h.click("join-voice");
    h.frames_until(|rt| is_connected(rt));
    assert!(h.rt.find("stage").is_some());
}

fn wants_two_clicks(h: &mut Harness) {
    h.change(|state| {
        state.change_settings(|settings| settings.voice.double_click_to_join = true);
    });
}

#[test]
fn with_the_setting_on_a_voice_channel_takes_a_double_click() {
    let mut h = in_server();
    wants_two_clicks(&mut h);
    h.click("channel-2201");
    assert_eq!(h.state().client().unwrap().channel, Some(LOUNGE));
    assert!(h.state().call().is_none());
    assert!(h.rt.find("join-voice").is_some());

    rest(&mut h, 2);
    h.click("channel-2201");
    assert!(h.state().call().is_none(), "too slow for a double click");

    let (x, y) = h.rt.find("channel-2201").unwrap();
    rest(&mut h, 2);
    for _ in 0..2 {
        h.rt.pointer_down(x, y);
        h.rt.pointer_up(x, y);
        h.rt.frame(0.1);
    }
    assert!(h.state().call().is_some());
}

#[test]
fn the_keyboard_and_the_button_join_at_once_even_with_the_setting_on() {
    let mut h = in_server();
    wants_two_clicks(&mut h);
    h.rt.update(|_, tx| tx.focus("channel-2201", true));
    h.rt.frame(0.0);
    key(&mut h, Key::Text(" ".into()));
    assert!(h.state().call().is_some());

    h.change(State::leave_voice);
    h.rt.frame(0.0);
    h.click("join-voice");
    assert!(h.state().call().is_some());
}

fn clock(h: &Harness) -> String {
    h.state().call_screen.clock().get().to_string()
}

fn check_clock(h: &mut Harness) -> String {
    let since = h.state().call_screen.since.unwrap();
    let before = since.elapsed().as_secs();
    h.rt.frame(0.0);
    let after = since.elapsed().as_secs();
    let shown = clock(h);
    assert!(
        (before..=after).any(|second| crate::format::call_time(second) == shown),
        "clock showed {shown} at {before}..={after} seconds"
    );
    shown
}

#[test]
fn the_call_counts_the_time_without_drawing_the_window_again() {
    let mut h = in_lounge();
    h.frames_until(|rt| !rt.state.call_screen.clock().get().is_empty());
    check_clock(&mut h);

    h.click("stage-full-screen");
    h.rt.frame(0.0);
    let hidden = clock(&h);
    h.change(|state| {
        state.call_screen.since = Instant::now().checked_sub(Duration::from_secs(90));
    });
    h.rt.frame(0.0);
    assert_eq!(clock(&h), hidden, "nobody can see it");
    key(&mut h, Key::Escape);
    check_clock(&mut h);

    for _ in 0..3 {
        h.rt.frame(1.0);
    }
    let ticked = (0..60).any(|_| {
        let before = (clock(&h), h.rt.stats.commits);
        std::thread::sleep(Duration::from_millis(50));
        h.rt.frame(0.05);
        clock(&h) != before.0 && h.rt.stats.commits == before.1
    });
    assert!(ticked, "only the digits are drawn");

    h.click("leave-call");
    let joining = Instant::now();
    h.click("channel-2201");
    h.frames_until(|rt| is_connected(rt) && rt.state.call_screen.since.is_some());
    assert!(
        h.state().call_screen.since.unwrap() >= joining,
        "a new call starts over"
    );
    check_clock(&mut h);
}

#[test]
fn the_voice_panel_shows_the_ping_and_switches_noise_suppression() {
    let mut h = in_lounge();
    h.frames_until(|rt| {
        rt.state
            .call_here()
            .is_some_and(|call| call.ping_ms().is_some())
    });
    h.frames_until(|rt| {
        let ping = rt.state.call_here().unwrap().ping_ms().unwrap();
        let wanted = format!("Ping: {ping} ms");
        rt.elements().iter().any(|element| {
            element.key.as_deref() == Some("call-signal")
                && element.label.as_deref() == Some(wanted.as_str())
        })
    });
    assert!(h.state().settings.voice.noise_suppression);
    h.click_call_button("toggle-noise-suppression");
    assert!(!h.state().settings.voice.noise_suppression);
}

#[test]
fn the_ping_stays_visible_for_a_screenshot() {
    let mut h = in_lounge();
    h.frames_until(|rt| rt.state.call_here().unwrap().ping_ms().is_some());
    h.point_at("call-line");
    h.rt.frame(0.5);
    h.point_at("call-signal");
    h.frames_until(|rt| rt.find("call-ping").is_some());
    let words = words_in(&h, "call-ping");
    assert_eq!(words.len(), 1);
    assert!(
        words[0]
            .strip_suffix(" ms")
            .is_some_and(|text| text.parse::<u32>().is_ok())
    );
    h.rt.physical_input(rune::PhysicalInput::Key {
        key: rune::PhysicalKeyCode::ShiftLeft,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
        pressed: true,
        repeat: false,
        text: None,
        consumed_mods: Mods::default(),
    });
    h.rt.frame(0.5);
    assert!(h.rt.find("call-ping").is_some());
    h.point_at("toggle-noise-suppression");
    h.frames_until(|rt| rt.find("call-ping").is_none());

    h.click("call-signal");
    h.rt.physical_input(rune::PhysicalInput::FocusLost);
    h.rt.pointer_move(500.0, 400.0);
    h.rt.frame(1.0);
    assert!(h.rt.find("connection-panel").is_some());
    assert!(h.rt.find("call-ping").is_none());
    key(&mut h, Key::Escape);
    h.frames_until(|rt| rt.find("connection-panel").is_none());
}

fn with_the_connection_panel_open() -> Harness {
    let mut h = in_lounge();
    h.frames_until(|rt| rt.state.call_here().unwrap().stats.is_some());
    h.click("call-signal");
    h.frames_until(|rt| rt.find("connection-panel").is_some());
    h.rt.frame(1.0);
    h
}

#[test]
fn call_controls_work_on_the_first_click_with_the_connection_panel_open() {
    let mut h = with_the_connection_panel_open();
    let open = |h: &Harness| h.rt.find("connection-panel").is_some();

    h.click("toggle-microphone");
    assert!(h.state().settings.voice.muted);
    assert!(open(&h));
    h.click("toggle-headphones");
    assert!(h.state().settings.voice.deafened);
    assert!(open(&h));
    h.click_call_button("toggle-noise-suppression");
    assert!(!h.state().settings.voice.noise_suppression);
    assert!(open(&h));

    key(&mut h, Key::Escape);
    h.frames_until(|rt| rt.find("connection-panel").is_none());
    h.click("call-signal");
    h.frames_until(|rt| rt.find("connection-panel").is_some());
    h.click("leave-call");
    assert!(h.state().call().is_none());
    h.frames_until(|rt| rt.find("connection-panel").is_none());
}

#[test]
fn choosing_a_device_replaces_the_connection_panel() {
    let mut h = with_the_connection_panel_open();
    h.right_click("toggle-microphone");
    h.frames_until(|rt| rt.find("device-menu").is_some());
    h.frames_until(|rt| rt.find("connection-panel").is_none());
}

#[test]
fn a_dialog_over_the_connection_panel_covers_the_call_controls() {
    let mut h = with_the_connection_panel_open();
    let (x, y) = h.point_at("leave-call");
    h.change(State::toggle_switcher);
    h.rt.frame(1.0);
    h.rt.pointer_down(x, y);
    h.rt.pointer_up(x, y);
    h.rt.frame(0.0);
    assert!(h.state().call().is_some());
    assert!(h.state().client().unwrap().switcher.is_none());
}

#[test]
fn a_press_outside_still_closes_the_connection_panel() {
    let mut h = with_the_connection_panel_open();
    h.rt.pointer_move(900.0, 300.0);
    h.rt.pointer_down(900.0, 300.0);
    h.rt.pointer_up(900.0, 300.0);
    h.frames_until(|rt| rt.find("connection-panel").is_none());
    assert!(h.state().call().is_some());
}

#[test]
fn the_connection_panel_reports_a_dropped_call_and_problems() {
    let mut h = with_the_connection_panel_open();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    let says = |h: &Harness, wanted: &str| {
        let words = words_in(h, "connection-panel");
        assert!(words.iter().any(|text| text == wanted), "{words:?}");
    };
    says(&h, "Voice connected");

    let problem = "Your microphone isn't working: the device was unplugged. ".repeat(12);
    h.change(|state| state.voice.problem = Some(problem.clone()));
    fake(&h).dispatch(
        "VOICE_SERVER_UPDATE",
        json!({"guild_id": "2000", "token": "voice", "endpoint": "ws://127.0.0.1:1/"}),
    );
    h.frames_until(|rt| rt.state.call_here().unwrap().status == Status::Connecting);
    h.rt.frame(0.0);
    says(&h, "Connecting");

    h.rt.frame(1.0);
    let elements = h.rt.elements();
    let alerts: Vec<_> = elements
        .iter()
        .filter(|element| !element.exiting && element.role == "alert")
        .collect();
    assert_eq!(alerts.len(), 1);
    assert!(alerts[0].path.contains("connection-panel/"));
    let [_, alert, _, height] = alerts[0].rect;
    let [_, signal, ..] = area(&h, "call-signal").unwrap();
    for key in ["debug-connection", "copy-connection"] {
        let [_, top, _, tall] = area(&h, key).unwrap();
        assert!(alert > 0.0 && alert + height <= top);
        assert!(top + tall <= signal);
    }
    h.click("debug-connection");
    assert!(h.state().call_screen.debug_connection);
    says(&h, "Connecting");
}

#[test]
fn the_connection_panel_keeps_the_actions_in_reach_in_a_short_window() {
    let mut h = in_lounge();
    h.frames_until(|rt| rt.state.call_here().unwrap().stats.is_some());
    let clipboard = rune::clipboard::memory();
    h.rt.use_clipboard(&clipboard);
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.rt.frame(1.0);
    h.click("call-signal");
    h.frames_until(|rt| rt.find("connection-panel").is_some());
    let readings = words_in(&h, "connection-panel");
    for label in ["Average ping:", "Last ping:", "Outbound packet loss rate:"] {
        assert!(readings.iter().any(|entry| entry == label), "{readings:?}");
    }
    let [_, signal, ..] = area(&h, "call-signal").unwrap();
    let [_, buttons, ..] = area(&h, "debug-connection").unwrap();
    let elements = h.rt.elements();
    let loss = elements
        .iter()
        .find(|element| element.text.as_deref() == Some("Outbound packet loss rate:"))
        .unwrap();
    assert!(loss.rect[1] + loss.rect[3] < buttons);
    for key in ["debug-connection", "copy-connection"] {
        let [left, top, width, height] = area(&h, key).unwrap();
        assert!(left > 0.0 && left + width <= 720.0);
        assert!(
            top > 0.0 && top + height <= signal,
            "{key}: {top} + {height} above {signal}"
        );
    }
    h.click("debug-connection");
    h.frames_until(|rt| rt.find("connection-details").is_some());
    h.click("copy-connection");
    let report = clipboard.text().unwrap();
    assert!(report.contains("Last ping:"));
    assert!(report.contains("Outbound packet loss: No data"));
    if let Some(code) = h.state().call_here().unwrap().privacy_code {
        assert!(!report.contains(&code));
    }
    h.click("debug-connection");
    h.frames_until(|rt| rt.find("connection-details").is_none());
    h.click("call-signal");
    h.frames_until(|rt| rt.find("connection-panel").is_none());
}

#[test]
fn the_whole_call_can_fill_the_screen() {
    let mut h = in_lounge();
    h.click("stage-full-screen");
    rest(&mut h, 2);
    assert!(h.rt.find("sidebar").is_none());
    assert!(h.rt.find("title-bar").is_none());
    assert_eq!(area(&h, "stage").unwrap(), [0.0, 0.0, 1200.0, 760.0]);
    assert!(h.rt.find("tile-camera-1000").is_some());

    h.click("stage-choose-microphone");
    key(&mut h, Key::Escape);
    assert!(h.rt.find("device-menu").is_none());
    assert!(h.rt.find("full-screen").is_some());
    key(&mut h, Key::Escape);
    assert!(h.rt.find("full-screen").is_none());
    assert!(h.rt.find("sidebar").is_some());

    h.click("stage-full-screen");
    h.click("stage-leave");
    h.rt.frame(0.0);
    assert!(h.rt.find("sidebar").is_some(), "nothing left to fill it");
}

#[test]
fn people_can_be_invited_from_the_call() {
    let mut h = in_lounge();
    let allowed = {
        let cache = h.state().client().unwrap().session.cache();
        cache.can_invite_to(cache.channel(LOUNGE).unwrap())
    };
    assert_eq!(h.rt.find("stage-invite").is_some(), allowed);
    assert!(allowed, "the demo account may invite");
    h.click("stage-invite");
    h.frames_until(|rt| rt.find("invite-link").is_some());
}

#[test]
fn a_direct_call_uses_the_same_tiles_above_the_chat() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("channel-5000");
    fake(&h).call_from("1001", "5000");
    h.frames_until(|rt| rt.find("stage-accept").is_some());
    h.click("stage-accept");
    h.frames_until(|rt| is_connected(rt) && rt.find("tile-camera-1001").is_some());
    rest(&mut h, 3);
    let [_, top, _, height] = area(&h, "stage").unwrap();
    let [_, composer, ..] = area(&h, "composer-box").unwrap();
    assert!(top + height < composer);
    for tile in ["tile-camera-1000", "tile-camera-1001"] {
        let [_, y, _, tall] = area(&h, tile).unwrap();
        assert!(y >= top && y + tall <= top + height);
    }
    assert!(h.rt.find("toggle-chat").is_none());
    assert!(h.rt.find("stage-microphone").is_some());
}

#[test]
fn bots_see_who_is_there_but_no_streams() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.change(|state| state.screen = Screen::Starting);
    h.change(|state| state.sign_in(AccountKind::Bot, "bot".to_owned()));
    h.frames_until(connected);
    h.click("guild-2000");
    h.click("channel-2201");
    h.frames_until(|rt| is_connected(rt) && rt.find("tile-camera-1002").is_some());
    assert!(h.rt.find("tile-stream-1002").is_none());
    let scene = h.state().scene().unwrap();
    assert!(scene.tiles.iter().all(|tile| tile.showing == Showing::Face));
}

#[test]
fn the_keyboard_brings_the_controls_back_and_keeps_them() {
    let mut h = in_lounge();
    rest(&mut h, 5);
    assert!(!h.state().call_screen.is_awake());
    h.rt.update(|_, tx| tx.focus("stage-leave", true));
    h.rt.frame(0.0);
    rest(&mut h, 6);
    assert!(h.state().call_screen.is_awake());
    h.rt.update(|_, tx| tx.focus("open-settings", true));
    h.rt.frame(0.0);
    rest(&mut h, 6);
    assert!(!h.state().call_screen.is_awake());
}

#[test]
fn going_to_a_message_shows_it_in_the_chat_panel() {
    let mut h = in_lounge();
    arrives(&mut h, "9001");
    h.click("toggle-chat");
    h.frames_until(|rt| rt.find("msg-9001").is_some());
    h.click("pins-button");
    h.frames_until(|rt| rt.find("pins-close").is_some());
    assert!(h.rt.find("msg-9001").is_none());
    h.change(|state| state.jump_to(MessageId::new(9001)));
    h.frames_until(|rt| rt.find("msg-9001").is_some());

    h.change(State::open_mentions);
    h.frames_until(|rt| rt.find("search-close").is_some());
    assert!(h.rt.find("chat-panel").is_none());
    h.change(|state| state.jump_to(MessageId::new(9001)));
    h.frames_until(|rt| rt.find("msg-9001").is_some());
    assert!(h.rt.find("search-close").is_none());
}

#[test]
fn the_channel_list_keeps_its_place_through_full_screen() {
    let mut h = in_lounge();
    for id in 2500..2540 {
        fake(&h).dispatch(
            "CHANNEL_CREATE",
            json!({
                "id": id.to_string(), "type": 0, "guild_id": "2000",
                "name": "more", "position": id,
            }),
        );
    }
    h.frames_until(|rt| rt.find("channel-2539").is_some());
    let (x, y) = h.rt.find("channel-2510").unwrap();
    h.rt.wheel(x, y, -200.0);
    h.frames_until(|rt| rt.find("channel-2510").unwrap().1 < y);
    h.rt.frame(1.0);
    let scrolled = area(&h, "channel-2510");
    h.click("stage-full-screen");
    h.frames_until(|rt| rt.find("channel-2510").is_none());
    key(&mut h, Key::Escape);
    h.frames_until(|rt| rt.find("channel-2510").is_some());
    h.rt.frame(1.0);
    assert_eq!(area(&h, "channel-2510"), scrolled);
}

#[test]
fn the_call_time_stays_on_screen_in_another_server() {
    let mut h = in_lounge();
    fake(&h).dispatch(
        "GUILD_CREATE",
        json!({"id": "2900", "properties": {"id": "2900", "name": "Elsewhere", "owner_id": "1000"},
            "roles": [{"id": "2900", "name": "@everyone", "permissions": "1024"}],
            "channels": [{"id": "2901", "type": 0, "name": "elsewhere"}]}),
    );
    h.frames_until(|rt| rt.find("guild-2900").is_some());
    let since = h.state().call_screen.since.unwrap();
    for (server, places) in [("guild-2900", 1), ("guild-2000", 2), ("guild-2900", 1)] {
        h.click(server);
        h.rt.frame(1.0);
        assert_eq!(h.state().call_screen.since, Some(since));
        let wanted = check_clock(&mut h);
        let times: Vec<_> =
            h.rt.elements()
                .into_iter()
                .filter(|element| element.key.as_deref() == Some("call-time") && !element.exiting)
                .collect();
        assert_eq!(times.len(), places, "in {server}");
        for time in &times {
            assert_eq!(time.text.as_deref(), Some(wanted.as_str()), "{}", time.path);
            assert!(time.opacity > 0.9 && time.rect[2] > 0.0, "{}", time.path);
        }
        assert!(times.iter().any(|time| time.path.contains("call-strip")));
    }
}
