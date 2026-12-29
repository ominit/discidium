use super::*;

const GENERAL: ChannelId = ChannelId::new(2101);
const HELP: ChannelId = ChannelId::new(2102);

fn rest(h: &mut Harness, key: &str) {
    h.point_at(key);
    for _ in 0..20 {
        h.rt.frame(0.02);
    }
}

fn loaded(rt: &Runtime<State>, channel: ChannelId) -> bool {
    rt.state
        .client()
        .unwrap()
        .session
        .cache()
        .messages(channel)
        .is_some_and(|history| history.history_loaded)
}

fn requests(h: &Harness, channel: ChannelId) -> usize {
    posted(
        &h.rt,
        "GET",
        &format!("/channels/{channel}/messages?limit=50"),
    )
    .len()
}

#[test]
fn hovering_a_server_warms_its_first_channel_without_reading_it() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let session = h.state().client().unwrap().session.clone();
    let unread = session.cache().unread_since(GENERAL);
    assert!(unread.is_some());
    rest(&mut h, "guild-2000");
    h.frames_until(|rt| loaded(rt, GENERAL));
    let client = h.state().client().unwrap();
    assert_eq!(client.channel, None);
    assert_eq!(client.place, Place::Home);
    assert_eq!(session.cache().unread_since(GENERAL), unread);
    let fake = h.state().backend.replay.as_ref().unwrap();
    assert!(
        !fake
            .sent()
            .iter()
            .any(|payload| payload["d"]["subscriptions"]["2000"]["channels"].is_object())
    );
    assert!(!fake.requests().iter().any(|r| r.path.ends_with("/ack")));
    h.click("guild-2000");
    assert!(h.rt.find("msg-3005").is_some());
    assert_eq!(requests(&h, GENERAL), 1);
}

#[test]
fn crossing_a_channel_or_waiting_on_voice_does_not_load_history() {
    let mut h = in_general();
    h.point_at("channel-2102");
    h.rt.frame(0.05);
    let (x, y) = h.place("channel-2201");
    h.rt.pointer_move(x, y);
    h.rt.frame(0.3);
    for channel in [HELP, ChannelId::new(2201)] {
        assert_eq!(requests(&h, channel), 0);
        assert!(!h.state().client().unwrap().session.history_loading(channel));
        assert!(!loaded(&h.rt, channel));
    }
    assert!(h.state().call().is_none());
}

#[test]
fn another_chat_is_ready_on_click_without_disturbing_the_current_draft() {
    let mut h = in_general();
    h.change(|s| s.composer_field().insert("still writing"));
    rest(&mut h, "channel-2102");
    h.frames_until(|rt| loaded(rt, HELP));
    let client = h.state().client().unwrap();
    assert_eq!(client.channel, Some(GENERAL));
    assert_eq!(client.composer.text, "still writing");
    assert!(h.rt.find("msg-3005").is_some());
    h.click("channel-2102");
    assert!(h.rt.find("msg-3203").is_some());
    assert_eq!(requests(&h, HELP), 1);
}

#[test]
fn hovering_a_friend_only_warms_an_existing_dm() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.frames_until(|rt| rt.find("friend-1001").is_some());
    rest(&mut h, "friend-1002");
    rest(&mut h, "friend-1001");
    let direct = ChannelId::new(5000);
    h.frames_until(|rt| loaded(rt, direct));
    assert!(posted(&h.rt, "POST", "/users/@me/channels").is_empty());
    assert_eq!(h.state().client().unwrap().channel, None);
    h.click("channel-5000");
    assert_eq!(h.state().client().unwrap().channel, Some(direct));
    assert!(loaded(&h.rt, direct));
    assert_eq!(requests(&h, direct), 1);
}

#[test]
fn resting_on_a_member_warms_the_card_but_does_not_open_it() {
    let mut h = in_general();
    h.frames_until(|rt| rt.find("member-1001").is_some());
    rest(&mut h, "member-1001");
    let user = discidium_core::model::UserId::new(1001);
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .session
            .cache()
            .profile(user, Some(GuildId::new(2000)))
            .is_some()
    });
    assert!(h.state().client().unwrap().profile.is_none());
    h.click("member-1001");
    assert!(h.texts().iter().any(|text| text == "she/her"));
    let fake = h.state().backend.replay.as_ref().unwrap();
    assert_eq!(
        fake.requests()
            .iter()
            .filter(|r| r.path.starts_with("/users/1001/profile"))
            .count(),
        1
    );
}

#[test]
fn missed_messages_refresh_without_blanking_the_previous_view_or_acknowledging_unseen_messages() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let fake = h.state().backend.replay.as_ref().unwrap();
    let path = "/channels/2101/messages?limit=50";
    fake.respond("GET", path, 503, json!({"message":"Unavailable"}));
    fake.respond(
        "GET",
        path,
        200,
        json!([{
            "id":"3999", "channel_id":"2101", "content":"caught up", "timestamp":"",
            "author":{"id":"1001", "username":"ada"}
        }]),
    );
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("channel-2102");
    h.frames_until(|rt| rt.find("msg-3203").is_some());
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "PASSIVE_UPDATE_V2",
        json!({
            "guild_id":"2000", "updated_channels":[{"id":"2101","last_message_id":"3999"}]
        }),
    );
    h.frames_until(|rt| !loaded(rt, GENERAL));
    let session = h.state().client().unwrap().session.clone();
    assert!(!session.ack_visible(GENERAL));
    h.click("channel-2101");
    assert!(h.rt.find("msg-3005").is_some());
    h.frames_until(|rt| rt.find("stale-history").is_some());
    assert!(h.rt.find("msg-3005").is_some());
    assert_eq!(requests(&h, GENERAL), 2);
    assert!(posted(&h.rt, "POST", "/channels/2101/messages/3999/ack").is_empty());
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.rt.frame(0.5);
    h.change(|s| s.scrolled_to_bottom(false));
    h.rt.frame(0.2);
    let [_, y, _, height] = area(&h, "scroll-bottom").unwrap();
    let [_, retry_y, _, _] = area(&h, "retry-history").unwrap();
    assert!(y + height <= retry_y);
    h.click("retry-history");
    h.frames_until(|rt| rt.find("msg-3999").is_some());
    assert!(h.rt.find("stale-history").is_none());
    assert_eq!(requests(&h, GENERAL), 3);
}

#[test]
fn a_gap_in_the_open_chat_is_filled_without_a_second_click() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.respond(
        "GET",
        "/channels/2101/messages?limit=50",
        200,
        json!([{
            "id":"3999", "channel_id":"2101", "content":"latest", "timestamp":"",
            "author":{"id":"1001", "username":"ada"}
        }]),
    );
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "PASSIVE_UPDATE_V2",
        json!({
            "guild_id":"2000", "updated_channels":[{"id":"2101","last_message_id":"3999"}]
        }),
    );
    h.frames_until(|rt| rt.find("msg-3999").is_some());
    assert_eq!(requests(&h, GENERAL), 2);
}

#[test]
fn a_failed_older_page_can_be_retried_without_reopening_the_chat() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let fake = h.state().backend.replay.as_ref().unwrap();
    let rows: Vec<_> = (4000..4050)
        .rev()
        .map(|id| {
            json!({
                "id":id.to_string(), "channel_id":"2103", "content":"history", "timestamp":"",
                "author":{"id":"1001","username":"ada"}
            })
        })
        .collect();
    fake.respond("GET", "/channels/2103/messages?limit=50", 200, json!(rows));
    let older = "/channels/2103/messages?before=4000&limit=50";
    fake.respond("GET", older, 503, json!({"message":"Unavailable"}));
    fake.respond("GET", older, 200, json!([]));
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("channel-2103");
    h.frames_until(|rt| rt.find("msg-4049").is_some());
    h.rt.frame(0.5);
    let (x, y) = h.place("msg-4049");
    h.rt.wheel(x, y, 5000.0);
    h.frames_until(|rt| rt.find("retry-older").is_some());
    assert_eq!(posted(&h.rt, "GET", older).len(), 1);
    h.click("retry-older");
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .snapshot
            .channel
            .as_ref()
            .is_some_and(|view| view.reached_start)
    });
    assert_eq!(posted(&h.rt, "GET", older).len(), 2);
    assert!(h.rt.find("retry-older").is_none());
    assert!(h.rt.find("msg-4000").is_some());
}
