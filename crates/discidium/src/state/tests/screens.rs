use discidium_core::OutgoingFile;

use super::*;

fn fake(h: &Harness) -> &FakeDiscord {
    h.state().backend.replay.as_ref().unwrap()
}

fn client(h: &Harness) -> &ClientScreen {
    h.state().client().unwrap()
}

fn asked_for_messages(rt: &Runtime<State>) -> bool {
    rt.state
        .backend
        .replay
        .iter()
        .flat_map(FakeDiscord::requests)
        .any(|request| request.path.contains("/messages?"))
}

fn settle(h: &mut Harness) {
    for _ in 0..20 {
        h.rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_locked_account_says_so_and_waits_for_discord() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    fake(&h).dispatch(
        "USER_REQUIRED_ACTION_UPDATE",
        json!({"required_action": "REQUIRE_VERIFIED_PHONE"}),
    );
    h.frames_until(|rt| rt.find("locked").is_some());
    assert!(
        h.texts()
            .iter()
            .any(|text| text.contains("Verify a phone number"))
    );
    h.change(|state| state.select_guild(GuildId::new(2000)));
    settle(&mut h);
    assert!(!asked_for_messages(&h.rt));

    fake(&h).dispatch(
        "USER_REQUIRED_ACTION_UPDATE",
        json!({"required_action": null}),
    );
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    assert!(h.rt.find("locked").is_none());
}

#[test]
fn refused_history_can_be_tried_again() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    let path = "/channels/2103/messages?limit=50";
    fake(&h).respond(
        "GET",
        path,
        403,
        json!({"code": 50001, "message": "Missing Access"}),
    );
    h.click("channel-2103");
    h.frames_until(|rt| rt.find("history-error").is_some());
    assert!(h.texts().iter().any(|text| text.contains("Missing Access")));

    let asked = |rt: &Runtime<State>| posted(rt, "GET", path).len();
    assert_eq!(asked(&h.rt), 1);
    h.click("retry-history");
    h.frames_until(|rt| asked(rt) == 2);
}

#[test]
fn going_back_to_a_server_opens_the_last_channel() {
    let mut h = in_general();
    h.click("channel-2102");
    h.click("home");
    h.click("guild-2000");
    assert_eq!(client(&h).channel, Some(ChannelId::new(2102)));
}

#[test]
fn opening_the_same_channel_keeps_the_draft() {
    let mut h = in_general();
    h.change(|state| state.composer_field().insert("half a thought"));
    h.click("channel-2101");
    assert_eq!(h.state().client().unwrap().composer.text, "half a thought");
}

#[test]
fn attached_files_wait_for_enter() {
    let mut h = in_general();
    let dir = tempfile::tempdir().unwrap();
    let keep = dir.path().join("keep.txt");
    let drop = dir.path().join("drop.txt");
    std::fs::write(&keep, "keep").unwrap();
    std::fs::write(&drop, "drop").unwrap();
    h.change(|state| state.stage(vec![keep, drop]));
    h.rt.frame(0.0);
    let ids: Vec<u64> = client(&h).files.iter().map(|file| file.id).collect();
    h.click(&format!("unstage-{}", ids[1]));
    assert_eq!(client(&h).files.len(), 1);
    assert_eq!(client(&h).files[0].name, "keep.txt");
    assert!(posted(&h.rt, "POST", "/channels/2101/messages").is_empty());

    h.change(|state| state.composer_field().insert("here"));
    h.change(|state| state.send());
    assert!(client(&h).files.is_empty());
    h.frames_until(|rt| !posted(rt, "POST", "/channels/2101/messages").is_empty());
    let sent = posted(&h.rt, "POST", "/channels/2101/messages").remove(0);
    assert_eq!(sent["content"], "here");
    assert_eq!(sent["attachments"][0]["filename"], "keep.txt");
    h.frames_until(|rt| rt.state.client().unwrap().uploading == 0);
}

#[test]
fn a_pasted_image_is_staged_with_a_preview() {
    let mut h = in_general();
    h.change(|state| state.stage_image(vec![1, 2, 3]));
    let staged = h.change(|state| std::mem::take(&mut state.client_mut().unwrap().files));
    assert!(staged[0].preview.is_some());
    let files = files::outgoing(staged);
    assert!(matches!(&files[0], OutgoingFile::Ready(file) if file.bytes == [1, 2, 3]));
}

#[test]
fn collapsing_a_category_hides_its_channels_and_tells_discord() {
    let mut h = in_general();
    let category = client(&h)
        .snapshot
        .channels
        .iter()
        .find(|item| item.look == crate::snapshot::ChannelLook::Category)
        .unwrap()
        .id;
    h.click(&format!("channel-{category}"));
    let shown: Vec<ChannelId> = client(&h)
        .snapshot
        .channels
        .iter()
        .map(|item| item.id)
        .collect();
    assert!(
        shown.contains(&ChannelId::new(2101)),
        "the open channel stays"
    );
    assert!(!shown.contains(&ChannelId::new(2104)));
    let path = "/users/@me/guilds/settings";
    h.frames_until(|rt| !posted(rt, "PATCH", path).is_empty());
    assert_eq!(
        posted(&h.rt, "PATCH", path)[0]["guilds"]["2000"]["channel_overrides"]
            [category.to_string()],
        json!({"collapsed": true})
    );
}

#[test]
fn a_status_picked_on_another_client_is_followed() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let settings = discidium_core::model::UserSettings {
        has_status: true,
        status: Some(discidium_core::model::Status::Invisible),
        ..discidium_core::model::UserSettings::default()
    };
    fake(&h).dispatch(
        "USER_SETTINGS_PROTO_UPDATE",
        json!({"settings": {"type": 1, "proto": settings.to_proto()}, "partial": true}),
    );
    h.frames_until(|rt| {
        rt.state.backend.replay.as_ref().is_some_and(|fake| {
            fake.sent()
                .iter()
                .any(|payload| payload["op"] == 3 && payload["d"]["status"] == "invisible")
        })
    });
    let presences = fake(&h)
        .sent()
        .iter()
        .filter(|payload| payload["op"] == 3)
        .count();
    h.state().report_presence();
    h.state().report_presence();
    settle(&mut h);
    let after = fake(&h)
        .sent()
        .iter()
        .filter(|payload| payload["op"] == 3)
        .count();
    assert_eq!(presences, after, "an unchanged presence isn't sent again");
}

#[test]
fn closing_a_conversation_asks_discord_to_close_it() {
    let mut h = Harness::demo();
    h.frames_until(|rt| rt.find("channel-5000").is_some());
    h.right_click("channel-5000");
    h.click("context-close");
    h.frames_until(|rt| !posted(rt, "DELETE", "/channels/5000?silent=false").is_empty());
}

#[test]
fn hovering_a_message_offers_its_actions() {
    let mut h = in_general();
    let (x, y) = h.rt.find("msg-3005").unwrap();
    h.rt.pointer_move(x, y);
    h.click("quick-reply-3005");
    assert!(matches!(client(&h).draft, Draft::Reply { .. }));
    h.click("more-3005");
    assert!(h.rt.find("message-actions").is_some());
}

#[test]
fn clicking_beside_a_dialog_closes_it() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("add-server");
    let press = |h: &mut Harness, x, y| {
        h.rt.frame(0.5);
        h.rt.pointer_down(x, y);
        h.rt.pointer_up(x, y);
        h.rt.frame(0.0);
    };
    let (x, y) = h.rt.find("join-dialog").unwrap();
    press(&mut h, x, y);
    assert!(h.rt.find("join-dialog").is_some());
    press(&mut h, 20.0, 740.0);
    assert!(h.rt.find("join-dialog").is_none());
}
