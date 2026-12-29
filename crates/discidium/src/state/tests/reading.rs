use super::*;

const NEWS: ChannelId = ChannelId::new(2103);

fn reading() -> Harness {
    scroll_back(49, 980.0, None)
}

const OLDER: &str = "/channels/2103/messages?before=4000&limit=50";

pub(super) fn scroll_back(count: u64, distance: f32, data: Option<PathBuf>) -> Harness {
    let mut h = Harness::build_in(Recording::demo(), None, data);
    h.frames_until(connected);
    let rows: Vec<_> = (4000..4000 + count).rev().map(|id| json!({
        "id":id.to_string(), "channel_id":"2103", "content":format!("Message {id}\nSome more text."), "timestamp":"",
        "author":{"id":"1001","username":"ada"}
    })).collect();
    h.state().backend.replay.as_ref().unwrap().respond(
        "GET",
        "/channels/2103/messages?limit=50",
        200,
        json!(rows),
    );
    if count == 50 {
        let fake = h.state().backend.replay.as_ref().unwrap();
        fake.respond("GET", OLDER, 503, json!({"message":"Busy"}));
        fake.respond(
            "GET",
            OLDER,
            200,
            json!([{
                "id":"3999", "channel_id":"2103", "content":"earlier", "timestamp":"",
                "author":{"id":"1001","username":"ada"}
            }]),
        );
    }
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.click("channel-2103");
    h.frames_until(|rt| rt.find("msg-4048").is_some());
    h.rt.frame(0.5);
    let (x, y) = h.place("conversation");
    h.rt.wheel(x, y, distance);
    for _ in 0..6 {
        h.rt.frame(0.2);
    }
    assert!(!h.state().client().unwrap().at_bottom);
    h
}

pub(super) fn visible(h: &Harness) -> Vec<(String, f32)> {
    let [_, top, _, height] = area(h, "conversation").unwrap();
    let mut rows: Vec<_> =
        h.rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| {
                let key = element.key?;
                let [_, y, _, row_height] = element.rect;
                (key.starts_with("msg-") && y + row_height > top && y < top + height)
                    .then_some((key, y - top))
            })
            .collect();
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    rows
}

pub(super) fn check(h: &Harness, row: &(String, f32)) {
    let rows = visible(h);
    assert!(
        rows.iter()
            .any(|(key, y)| *key == row.0 && (*y - row.1).abs() <= 1.0),
        "wanted {row:?}, got {rows:?}"
    );
    assert!(!h.state().client().unwrap().at_bottom);
}

#[test]
fn returning_to_a_channel_keeps_the_same_row_in_place_and_the_new_messages_unread() {
    let mut h = reading();
    let rows = visible(&h);
    assert!(!rows.iter().any(|(key, _)| key == "msg-4048"));
    h.click("channel-2101");
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.dispatch(
        "MESSAGE_CREATE",
        json!({
            "id":"4050", "channel_id":"2103", "content":"new", "timestamp":"",
            "author":{"id":"1001","username":"ada"}
        }),
    );
    let unread = |rt: &Runtime<State>| {
        let cache = rt.state.client().unwrap().session.cache();
        cache.is_unread(cache.channel(NEWS).unwrap())
    };
    h.frames_until(|rt| {
        let cache = rt.state.client().unwrap().session.cache();
        cache
            .messages(NEWS)
            .unwrap()
            .get(MessageId::new(4050))
            .is_some()
    });
    assert!(unread(&h.rt));
    h.change(|s| s.last_input = Some(Instant::now()));
    h.click("channel-2103");
    check(&h, &rows[0]);
    h.rt.frame(0.5);
    check(&h, &rows[0]);
    assert!(unread(&h.rt));
    h.click("scroll-bottom");
    h.frames_until(|rt| !unread(rt));
    assert!(h.rt.find("msg-4050").is_some());
    h.click("channel-2101");
    h.click("channel-2103");
    assert!(h.rt.find("msg-4050").is_some());
    assert!(h.state().client().unwrap().at_bottom);
}

#[test]
fn a_deleted_reading_anchor_falls_back_to_the_next_visible_row() {
    let mut h = reading();
    let rows = visible(&h);
    let id = rows[0]
        .0
        .strip_prefix("msg-")
        .unwrap()
        .parse::<u64>()
        .unwrap();
    h.change(State::select_home);
    h.rt.frame(0.2);
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_DELETE",
        json!({
            "channel_id":"2103", "id":id.to_string()
        }),
    );
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .session
            .cache()
            .messages(NEWS)
            .unwrap()
            .get(MessageId::new(id))
            .is_none()
    });
    h.click("guild-2000");
    h.rt.frame(0.5);
    check(&h, &rows[1]);
}

#[test]
fn an_explicit_message_link_wins_over_the_saved_place() {
    let mut h = reading();
    h.click("channel-2101");
    h.change(|s| assert!(s.open_link(NEWS, Some(MessageId::new(4003)))));
    h.frames_until(|rt| rt.find("msg-4003").is_some());
    h.rt.frame(0.5);
    assert!(visible(&h).iter().any(|(key, _)| key == "msg-4003"));
}

#[test]
fn returning_after_a_resize_preserves_the_first_visible_message() {
    let mut h = reading();
    let before = visible(&h);
    h.click("channel-2101");
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.rt.frame(0.5);
    h.click("channel-2103");
    h.rt.frame(0.5);
    check(&h, &before[0]);
    assert_eq!(
        posted(&h.rt, "GET", "/channels/2103/messages?limit=50").len(),
        1
    );
}

#[test]
fn a_new_older_page_does_not_move_the_message_below_the_header() {
    let mut h = scroll_back(50, 10_000.0, None);
    h.frames_until(|rt| rt.find("retry-older").is_some());
    h.rt.frame(0.5);
    let rows = visible(&h);
    assert_eq!(rows[0].0, "msg-4000");
    assert!(rows[0].1 > 0.0);
    h.change(|s| {
        s.load_older();
        s.select_channel(ChannelId::new(2101));
    });
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .session
            .cache()
            .messages(NEWS)
            .unwrap()
            .get(MessageId::new(3999))
            .is_some()
    });
    h.click("channel-2103");
    h.rt.frame(0.5);
    check(&h, &rows[0]);
}

#[test]
fn losing_all_visible_rows_returns_to_unread_without_acknowledging_the_tail() {
    let mut h = reading();
    let ids: Vec<_> = visible(&h)
        .into_iter()
        .map(|(key, _)| key[4..].to_owned())
        .collect();
    assert!(ids.len() >= 4);
    h.click("channel-2101");
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.dispatch(
        "MESSAGE_DELETE_BULK",
        json!({"channel_id":"2103","ids":ids}),
    );
    fake.dispatch(
        "MESSAGE_ACK",
        json!({"channel_id":"2103","message_id":"4048"}),
    );
    for id in 4049..=4078 {
        fake.dispatch("MESSAGE_CREATE", json!({
            "id":id.to_string(), "channel_id":"2103", "content":"first line\nsecond line", "timestamp":"",
            "author":{"id":"1001","username":"ada"}
        }));
    }
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .session
            .cache()
            .messages(NEWS)
            .unwrap()
            .get(MessageId::new(4078))
            .is_some()
    });
    let unread = |h: &Harness| {
        h.state()
            .client()
            .unwrap()
            .session
            .cache()
            .unread_since(NEWS)
    };
    assert_eq!(unread(&h), Some(MessageId::new(4048)));
    h.change(|s| s.last_input = Some(Instant::now()));
    h.click("channel-2103");
    for _ in 0..4 {
        h.rt.frame(0.25);
        assert_eq!(unread(&h), Some(MessageId::new(4048)));
    }
    assert!(visible(&h).iter().any(|(key, _)| key == "msg-4049"));
    assert!(!h.state().client().unwrap().at_bottom);
}
