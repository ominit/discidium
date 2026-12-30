use discidium_audio::Ring;
use discidium_core::model::{Status, UserId};
use discidium_core::voice::Status as Line;
use serde_json::Value;

use super::*;

const ADA: ChannelId = ChannelId::new(5000);
const GROUP: ChannelId = ChannelId::new(5100);

fn home() -> Harness {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.frames_until(|rt| {
        rt.state
            .client()
            .is_some_and(|client| client.connection == ConnectionState::Connected)
    });
    h
}

fn fake(h: &Harness) -> &FakeDiscord {
    h.state().backend.replay.as_ref().unwrap()
}

fn sound(rt: &Runtime<State>) -> Option<Ring> {
    rt.state.voice.calls.sound
}

fn in_call(rt: &Runtime<State>, channel: ChannelId) -> bool {
    rt.state
        .call_here()
        .is_some_and(|call| call.channel == channel && call.status == Line::Connected)
}

fn posts(h: &Harness) -> Vec<(String, Value)> {
    fake(h)
        .requests()
        .into_iter()
        .filter(|request| request.method == "POST" && request.path.contains("/call/"))
        .map(|request| (request.path, request.body.unwrap_or_default()))
        .collect()
}

fn rung_by_ada() -> Harness {
    let mut h = home();
    fake(&h).call_from("1001", "5000");
    h.frames_until(|rt| rt.find("incoming-5000").is_some());
    h
}

fn notification_action(notice: &str, action: &str) -> Inbox {
    notify::clicked(rune_notify::Click {
        id: notice.to_owned(),
        info: vec![
            ("channel".into(), ADA.to_string()),
            ("rune.action".into(), action.to_owned()),
        ],
    })
    .unwrap()
}

fn background_ring() -> Harness {
    let mut h = home();
    h.change(State::add_account);
    fake(&h).call_from("1001", "5000");
    h.frames_until(|rt| !rt.state.voice.calls.incoming.is_empty());
    h
}

fn stays_quiet(h: &mut Harness) {
    h.frames_until(|rt| {
        let client = rt.state.client().unwrap();
        client.session.cache().is_ringing_me(ADA)
    });
    for _ in 0..5 {
        h.rt.frame(0.1);
    }
    assert!(h.rt.find("incoming-5000").is_none());
    assert_eq!(sound(&h.rt), None);
}

#[test]
fn ringing_does_not_move_the_call_avatar() {
    let mut h = home();
    h.click("channel-5000");
    h.click("start-call");
    h.frames_until(|rt| in_call(rt, ADA) && rt.find("stop-ringing-1001").is_some());
    let windows = [(1200.0, 760.0), (720.0, 480.0)];
    let geometry = |h: &mut Harness, window| {
        h.rt.set_viewport(window, 1.0);
        h.rt.frame(0.5);
        h.rt.frame(0.5);
        let [x, y, w, height] = area(h, "tile-camera-1001").unwrap();
        let [left, top, width, tall] = area(h, "face-camera-1001").unwrap();
        assert!((left + width / 2.0 - x - w / 2.0).abs() <= 1.0);
        assert!((top + tall / 2.0 - y - height / 2.0).abs() <= 1.0);
        if let Some([sx, sy, sw, sh]) = area(h, "stop-ringing-1001") {
            let [nx, _, nw, _] = area(h, "name-camera-1001").unwrap();
            assert!(sx >= nx + nw && sx + sw <= x + w && sy + sh <= y + height);
            assert!(sx >= left + width || sy >= top + tall);
        }
        [left, top, width, tall]
    };
    let before = windows.map(|window| geometry(&mut h, window));
    fake(&h).join_call("1001", "5000");
    h.frames_until(|rt| {
        rt.find("stop-ringing-1001").is_none() && rt.find("face-camera-1001").is_some()
    });
    assert_eq!(windows.map(|window| geometry(&mut h, window)), before);
}

#[test]
fn calling_a_friend_rings_them_until_they_answer() {
    let mut h = home();
    h.click("channel-5000");
    h.click("start-call");
    h.frames_until(|rt| in_call(rt, ADA) && rt.find("stop-ringing-1001").is_some());
    h.rt.frame(0.0);
    assert_eq!(sound(&h.rt), Some(Ring::Outgoing));
    assert!(h.rt.find("start-call").is_none());
    assert!(h.rt.find("tile-camera-1000").is_some());
    assert!(h.texts().iter().any(|text| text == "Ringing"));

    fake(&h).join_call("1001", "5000");
    h.frames_until(|rt| {
        rt.find("tile-camera-1001").is_some() && rt.find("stop-ringing-1001").is_none()
    });
    h.rt.frame(0.0);
    assert!(sound(&h.rt).is_none());

    h.click("stage-leave");
    h.frames_until(|rt| rt.find("tile-camera-1000").is_none());
    assert!(h.state().call().is_none());
    assert!(h.rt.find("caller-1001").is_some());
    h.click("join-call");
    h.frames_until(|rt| in_call(rt, ADA));
    assert_eq!(
        posts(&h),
        [(
            "/channels/5000/call/ring".to_owned(),
            json!({"recipients": null})
        )]
    );
}

#[test]
fn one_person_can_be_left_alone_or_rung_again() {
    let mut h = home();
    h.click("channel-5100");
    h.click("start-call");
    h.frames_until(|rt| rt.find("stop-ringing-1002").is_some());
    h.click("stop-ringing-1002");
    h.frames_until(|rt| rt.find("ring-1002").is_some());
    assert!(h.rt.find("stop-ringing-1003").is_some());
    h.click("ring-1002");
    h.frames_until(|rt| rt.find("stop-ringing-1002").is_some());
}

#[test]
fn answering_opens_the_conversation_and_joins() {
    let mut h = home();
    h.click("guild-2000");
    fake(&h).call_from("1001", "5000");
    h.frames_until(|rt| rt.find("incoming-5000").is_some());
    assert_eq!(sound(&h.rt), Some(Ring::Incoming));
    assert!(h.texts().iter().any(|text| text == "Incoming call"));
    h.click("accept-5000");
    h.frames_until(|rt| in_call(rt, ADA));
    assert_eq!(h.state().client().unwrap().channel, Some(ADA));
    assert!(h.rt.find("incoming-5000").is_none());
    assert_eq!(sound(&h.rt), None);
    assert!(posts(&h).is_empty());
}

#[test]
fn accepting_a_notification_returns_to_the_account_that_rang() {
    let mut h = background_ring();
    let call = h.state().voice.calls.incoming[0].clone();
    assert_eq!(
        notify::incoming(&call),
        rune_notify::Notification::new(&call.notice, "Ada")
            .body("Incoming call")
            .info("channel", "5000")
            .action("accept", "Accept")
            .action("decline", "Decline")
    );
    h.change(|state| state.receive(notification_action(&call.notice, "accept")));
    h.frames_until(|rt| in_call(rt, ADA));
    let client = h.state().client().unwrap();
    assert_eq!(client.session.id(), call.session);
    assert_eq!(client.channel, Some(ADA));
    assert!(posts(&h).is_empty());
}

#[test]
fn declining_a_notification_leaves_login_open_and_consumes_the_action() {
    let mut h = background_ring();
    let notice = h.state().voice.calls.incoming[0].notice.clone();
    h.change(|state| {
        state.receive(notification_action(&notice, "decline"));
        state.receive(notification_action(&notice, "accept"));
        state.receive(notification_action(&notice, "decline"));
    });
    h.frames_until(|rt| {
        rt.state.voice.calls.incoming.is_empty()
            && rt
                .state
                .behind
                .as_ref()
                .is_some_and(|client| !client.session.cache().is_ringing_me(ADA))
    });
    assert!(matches!(h.state().screen, Screen::Login(_)));
    assert!(h.state().call().is_none());
    assert_eq!(
        posts(&h),
        [("/channels/5000/call/stop-ringing".to_owned(), json!({}))]
    );
}

#[test]
fn an_old_notification_cannot_answer_or_decline_a_new_ring_in_the_same_call() {
    let mut h = rung_by_ada();
    let notice = h.state().voice.calls.incoming[0].notice.clone();
    fake(&h).stop_ringing("1000", "5000");
    h.frames_until(|rt| rt.state.voice.calls.incoming.is_empty());
    fake(&h).call_from("1001", "5000");
    h.frames_until(|rt| !rt.state.voice.calls.incoming.is_empty());
    h.change(|state| {
        state.receive(notification_action(&notice, "accept"));
        state.receive(notification_action(&notice, "decline"));
    });
    h.rt.frame(0.0);
    assert!(h.state().call().is_none());
    assert!(posts(&h).is_empty());
    assert_eq!(sound(&h.rt), Some(Ring::Incoming));
}

#[test]
fn a_notification_checks_the_live_call_even_before_the_next_frame() {
    let mut h = rung_by_ada();
    let previous = h.state().voice.calls.incoming[0].clone();
    fake(&h).leave_call("1001", "5000");
    fake(&h).call_from("1001", "5000");
    h.frames_until(|rt| {
        rt.state
            .voice
            .calls
            .incoming
            .first()
            .is_some_and(|call| call.notice != previous.notice)
    });
    let click = notification_action(&previous.notice, "accept");
    h.change(|state| {
        state.voice.calls.incoming = vec![previous];
        state.receive(click);
    });
    assert!(h.state().call().is_none());
    assert_ne!(h.state().client().unwrap().channel, Some(ADA));
}

#[test]
fn declining_is_quiet_at_once_and_the_call_can_still_be_joined() {
    let mut h = rung_by_ada();
    h.click("decline-5000");
    h.rt.frame(0.0);
    assert!(h.rt.find("incoming-5000").is_none());
    assert_eq!(sound(&h.rt), None);
    h.frames_until(|rt| {
        !rt.state
            .client()
            .unwrap()
            .session
            .cache()
            .is_ringing_me(ADA)
    });
    assert_eq!(
        posts(&h),
        [("/channels/5000/call/stop-ringing".to_owned(), json!({}))]
    );
    fake(&h).call_from("1001", "5000");
    h.frames_until(|rt| rt.find("incoming-5000").is_some());
}

#[test]
fn ringing_stops_when_it_is_cancelled_timed_out_or_answered_elsewhere() {
    let stops: [fn(&FakeDiscord); 3] = [
        |fake| fake.leave_call("1001", "5000"),
        |fake| fake.stop_ringing("1000", "5000"),
        |fake| {
            fake.dispatch(
                "VOICE_STATE_UPDATE",
                json!({"guild_id": null, "channel_id": "5000", "user_id": "1000",
                    "session_id": "phone"}),
            );
        },
    ];
    for stop in stops {
        let mut h = rung_by_ada();
        stop(fake(&h));
        h.frames_until(|rt| rt.find("incoming-5000").is_none());
        assert_eq!(sound(&h.rt), None);
    }
}

#[test]
fn ringing_pauses_while_the_connection_is_down() {
    let mut h = rung_by_ada();
    let id = h.state().client().unwrap().session.id();
    let connection = |state| Inbox::Client {
        session: id,
        event: ClientEvent::Connection(state),
    };
    let lost = connection(ConnectionState::Reconnecting {
        reason: "gone".to_owned(),
    });
    h.change(|state| state.receive(lost));
    h.frames_until(|rt| rt.find("incoming-5000").is_none());
    assert_eq!(sound(&h.rt), None);
    h.change(|state| state.receive(connection(ConnectionState::Connected)));
    h.frames_until(|rt| rt.find("incoming-5000").is_some());
}

#[test]
fn do_not_disturb_and_muted_conversations_stay_quiet() {
    let mut h = home();
    h.change(|state| state.set_status(Status::Dnd, None));
    fake(&h).call_from("1001", "5000");
    stays_quiet(&mut h);
    h.click("channel-5000");
    h.frames_until(|rt| rt.find("stage-accept").is_some());

    let mut h = home();
    fake(&h).dispatch(
        "USER_GUILD_SETTINGS_UPDATE",
        json!({"guild_id": null, "channel_overrides": [{"channel_id": "5000", "muted": true}]}),
    );
    fake(&h).call_from("1001", "5000");
    stays_quiet(&mut h);
}

#[test]
fn the_sounds_setting_silences_the_ring_but_not_the_card() {
    let mut h = rung_by_ada();
    h.change(|state| state.change_settings(|settings| settings.voice.sounds = false));
    h.frames_until(|rt| sound(rt).is_none());
    assert!(h.rt.find("incoming-5000").is_some());
}

#[test]
fn an_open_conversation_shows_the_call_itself() {
    let mut h = home();
    h.click("channel-5000");
    fake(&h).call_from("1001", "5000");
    h.frames_until(|rt| rt.find("stage-accept").is_some() && sound(rt) == Some(Ring::Incoming));
    assert!(h.rt.find("incoming-5000").is_none());
    h.click("open-settings");
    h.frames_until(|rt| rt.find("incoming-5000").is_some());
    h.click("decline-5000");
    h.frames_until(|rt| sound(rt).is_none());
}

#[test]
fn being_alone_for_three_minutes_ends_a_direct_call() {
    let mut h = home();
    h.click("channel-5000");
    h.click("start-call");
    h.frames_until(|rt| in_call(rt, ADA) && rt.state.voice.calls.alone.is_some());
    fake(&h).join_call("1001", "5000");
    h.frames_until(|rt| rt.state.voice.calls.alone.is_none());
    fake(&h).leave_call("1001", "5000");
    h.frames_until(|rt| rt.state.voice.calls.alone.is_some());
    h.change(|s| s.voice.calls.alone.as_mut().unwrap().1 -= Duration::from_mins(2));
    h.rt.frame(0.0);
    assert!(h.state().call().is_some());
    h.change(|s| s.voice.calls.alone.as_mut().unwrap().1 -= Duration::from_mins(1));
    h.frames_until(|rt| rt.state.call().is_none());
    h.frames_until(|rt| rt.find("notice").is_some());
}

#[test]
fn switching_direct_calls_restarts_the_time_alone() {
    let mut h = home();
    let other = ChannelId::new(5200);
    fake(&h).dispatch(
        "CHANNEL_CREATE",
        json!({
            "id":"5200", "type":1, "recipients":[{"id":"1002","username":"grace"}]
        }),
    );
    h.frames_until(|rt| rt.find("channel-5200").is_some());
    h.change(|s| s.enter_voice(ADA));
    h.frames_until(|rt| in_call(rt, ADA) && rt.state.voice.calls.alone.is_some());
    let switch = Instant::now();
    h.change(|s| {
        s.voice.calls.alone.as_mut().unwrap().1 -= Duration::from_mins(2);
        s.enter_voice(other);
    });
    h.frames_until(|rt| in_call(rt, other) && rt.state.voice.calls.alone.is_some());
    let ((_, channel), since) = h.state().voice.calls.alone.unwrap();
    assert_eq!(channel, other);
    assert!(since >= switch);
}

#[test]
fn waiting_alone_in_a_group_call_is_fine() {
    let mut h = home();
    fake(&h).dispatch(
        "CHANNEL_UPDATE",
        json!({
            "id":"5100", "type":3, "name":"Trip", "recipients":[{"id":"1002","username":"grace"}]
        }),
    );
    h.frames_until(|rt| {
        let cache = rt.state.client().unwrap().session.cache();
        cache.recipients(cache.channel(GROUP).unwrap()).len() == 1
    });
    h.click("channel-5100");
    h.click("start-call");
    h.frames_until(|rt| in_call(rt, GROUP));
    h.rt.frame(0.1);
    assert!(h.state().voice.calls.alone.is_none());
}

#[test]
fn says_why_someone_cannot_be_called() {
    let mut h = home();
    fake(&h).respond(
        "GET",
        "/channels/5000/call",
        403,
        json!({"message": "no", "code": 50013}),
    );
    h.click("channel-5000");
    h.click("start-call");
    h.frames_until(|rt| rt.find("notice").is_some());
    let notice = h.state().client().unwrap().notice.clone();
    assert_eq!(
        notice.as_deref(),
        Some("You can't call Ada because you aren't friends.")
    );
    assert!(h.state().call().is_none());
    assert!(!h.state().is_calling(ADA));
}

#[test]
fn a_missed_call_offers_to_call_back() {
    let mut h = rung_by_ada();
    fake(&h).leave_call("1001", "5000");
    h.frames_until(|rt| rt.find("incoming-5000").is_none());
    h.click("channel-5000");
    let missed = |h: &Harness| {
        h.texts()
            .iter()
            .any(|text| text == "You missed a call from Ada that lasted 2 minutes.")
    };
    h.frames_until(|rt| {
        rt.elements()
            .into_iter()
            .any(|element| element.text.as_deref() == Some("Call back"))
    });
    assert!(missed(&h));
    let message = h
        .state()
        .client()
        .and_then(|client| client.snapshot.channel.as_ref())
        .and_then(|channel| channel.messages.iter().find(|item| item.call.is_some()))
        .unwrap()
        .id;
    h.click(&format!("call-action-{message}"));
    h.frames_until(|rt| in_call(rt, ADA));
}

#[test]
fn the_call_strip_leads_back_to_the_conversation() {
    let mut h = home();
    h.click("channel-5000");
    h.click("start-call");
    h.frames_until(|rt| in_call(rt, ADA));
    h.click("guild-2000");
    h.frames_until(|rt| rt.state.client().unwrap().channel != Some(ADA));
    h.click("call-place");
    h.frames_until(|rt| rt.state.client().unwrap().channel == Some(ADA));
}

#[test]
fn notices_name_the_caller_and_the_group() {
    let mut h = home();
    fake(&h).call_from("1002", "5100");
    h.frames_until(|rt| !rt.state.voice.calls.incoming.is_empty());
    let call = h.state().voice.calls.incoming[0].clone();
    assert_eq!(call.caller.as_ref().unwrap().id, UserId::new(1002));
    assert_eq!(call.title(), "Grace");
    assert_eq!(call.detail(), "Incoming call in Grace, linus");
}

#[test]
fn bots_see_nothing_about_calls() {
    let mut h = home();
    h.change(|state| state.screen = Screen::Starting);
    h.change(|state| state.sign_in(AccountKind::Bot, "bot".to_owned()));
    h.frames_until(connected);
    h.click("channel-5000");
    h.frames_until(|rt| rt.find("pins-button").is_some());
    assert!(h.rt.find("start-call").is_none());
}

#[test]
fn cameras_show_up_in_a_direct_call() {
    let mut h = home();
    h.click("channel-5000");
    fake(&h).video_call_from("1001", "5000");
    h.frames_until(|rt| rt.find("stage-accept").is_some());
    h.click("stage-accept");
    let camera = discidium_core::Feed::Camera(UserId::new(1001));
    h.frames_until(|rt| {
        let scene = rt.state.scene();
        scene.is_some_and(|scene| {
            let mut tiles = scene.tiles.iter();
            tiles.any(|tile| {
                tile.feed == camera && tile.showing == crate::state::stage::Showing::Playing
            })
        })
    });
    assert!(h.rt.find("tile-camera-1001").is_some());
    h.click("stage-leave");
    h.frames_until(|rt| rt.state.call().is_none());
    assert!(h.state().scene().is_none());
}
