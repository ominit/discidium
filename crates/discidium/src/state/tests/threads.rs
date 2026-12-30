use super::*;

pub(super) fn demo() -> Harness {
    let mut recording = Recording::demo();
    let now = unix_ms();
    let minutes_ago = |minutes: u64| MessageId::from_timestamp_ms(now - 60_000 * minutes);
    for entry in &mut recording.entries {
        if let discidium_replay::Entry::GatewayReceived { payload } = entry
            && payload["t"] == "READY"
        {
            let guild = &mut payload["d"]["guilds"][0];
            guild["owner_id"] = json!("1001");
            let threads = guild["threads"].as_array_mut().unwrap();
            threads[0]["last_message_id"] = json!(minutes_ago(12));
            for (id, name, user, minutes) in [
                ("2111", "Borrow checker questions", "1003", 125),
                ("2112", "Release checklist", "1002", 3),
                ("2113", "Weekend meetup", "1005", 47),
                ("2114", "Old plans", "1002", 2),
                ("2115", "Private plans", "1002", 1),
            ] {
                threads.push(json!({
                    "id": id, "name": name, "type": if id == "2115" { 12 } else { 11 },
                    "owner_id": user, "parent_id": "2101", "last_message_id": minutes_ago(minutes),
                    "thread_metadata": {"archived": id == "2114"},
                }));
            }
        }
    }
    let mut h = Harness::with(recording);
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h
}

pub(super) fn preview(h: &mut Harness) {
    h.point_at("channel-2101");
    h.frames_until(|rt| rt.find("thread-preview").is_some());
}

#[test]
fn a_thread_sync_replaces_membership_without_hiding_the_open_thread() {
    let mut h = demo();
    assert!(h.rt.find("channel-2110").is_some());
    for id in [2111, 2112, 2113] {
        assert!(h.rt.find(&format!("channel-{id}")).is_none());
    }
    h.click("channel-2110");
    let active = |id: &str| {
        json!({
            "id": id, "type": 11, "parent_id": "2101", "name": format!("topic {id}"),
            "last_message_id": MessageId::from_timestamp_ms(unix_ms()),
        })
    };
    servers::fake(h.state()).dispatch(
        "THREAD_LIST_SYNC",
        json!({
            "guild_id": "2000", "channel_ids": ["2101"],
            "threads": [active("2110"), active("2112"), active("2113")],
            "members": [{"id":"2112", "user_id":"1000"}, {"id":"2113", "user_id":"1003"}],
        }),
    );
    h.frames_until(|rt| rt.find("channel-2112").is_some());
    assert!(h.rt.find("channel-2110").is_some());
    assert!(h.rt.find("channel-2113").is_none());
    h.click("channel-2102");
    h.frames_until(|rt| rt.find("channel-2110").is_none());
    preview(&mut h);
    assert!(h.rt.find("active-thread-2110").is_some());
    assert!(h.rt.find("active-thread-2113").is_some());
}

fn participant(id: &str, status: &str) -> serde_json::Value {
    json!({
        "user_id": id,
        "member": {"user": {"id": id, "username": format!("person{id}")}, "nick": format!("reader{id}")},
        "presence": {"user": {"id": id}, "status": status},
    })
}

fn subscribed(
    rt: &Runtime<State>,
    threads: serde_json::Value,
    channels: serde_json::Value,
) -> bool {
    servers::fake(&rt.state).sent().iter().any(|payload| {
        let details = &payload["d"]["subscriptions"]["2000"];
        payload["op"] == 37
            && details["thread_member_lists"] == threads
            && details["channels"] == channels
    })
}

#[test]
fn the_thread_member_panel_follows_the_roster_not_the_guild_ranges() {
    let mut h = in_general();
    h.frames_until(|rt| rt.find("member-1001").is_some());
    let guild_counts = h.state().client().unwrap().snapshot.member_counts;
    h.click("channel-2110");
    h.frames_until(|rt| subscribed(rt, json!(["2110"]), json!({})));
    let snapshot = &h.state().client().unwrap().snapshot;
    assert_eq!(snapshot.members.count(), 0);
    assert_eq!(snapshot.member_counts, None);
    servers::fake(h.state()).dispatch(
        "THREAD_MEMBER_LIST_UPDATE",
        json!({
            "guild_id": "2000", "thread_id": "2110",
            "members": [participant("7201", "online"), participant("7202", "offline")],
        }),
    );
    h.frames_until(|rt| rt.find("member-7201").is_some() && rt.find("member-7202").is_some());
    let snapshot = &h.state().client().unwrap().snapshot;
    let counts = snapshot.member_counts.unwrap();
    assert_eq!((counts.online, counts.total), (1, 2));
    assert_eq!(snapshot.members.count(), 4);
    assert!((0..4).all(|row| snapshot.members.get(row).is_some()));
    assert!(
        h.rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("reader7201"))
    );
    assert!(h.rt.find("member-1001").is_none());

    servers::fake(h.state()).dispatch(
        "THREAD_MEMBER_LIST_UPDATE",
        json!({
            "guild_id": "2000", "thread_id": "2121", "members": [participant("7204", "offline")],
        }),
    );
    servers::fake(h.state()).dispatch(
        "PRESENCE_UPDATE",
        json!({
            "user": {"id": "7202"}, "guild_id": "2000", "status": "idle",
        }),
    );
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .snapshot
            .member_counts
            .is_some_and(|counts| counts.online == 2)
    });
    servers::fake(h.state()).dispatch(
        "THREAD_MEMBERS_UPDATE",
        json!({
            "guild_id": "2000", "id": "2110",
            "removed_member_ids": ["7201"], "added_members": [participant("7203", "offline")],
        }),
    );
    h.frames_until(|rt| rt.find("member-7203").is_some() && rt.find("member-7201").is_none());
    assert!(h.rt.find("member-7202").is_some());
    h.click("channel-2101");
    h.frames_until(|rt| subscribed(rt, json!([]), json!({"2101": [[0,99]]})));
    assert!(h.rt.find("member-1001").is_some());
    assert_eq!(
        h.state().client().unwrap().snapshot.member_counts,
        guild_counts
    );
    assert!(h.rt.find("member-7203").is_none());
}

#[test]
fn hover_shows_recent_visible_threads_and_can_cross_to_a_row() {
    let mut h = demo();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    preview(&mut h);
    let list = h.state().client().unwrap().threads.as_ref().unwrap();
    assert_eq!(
        list.rows.iter().map(|t| t.id.get()).collect::<Vec<_>>(),
        [2112, 2110, 2113]
    );
    assert_eq!(list.rows[0].starter.as_ref().unwrap().id.get(), 1002);
    let [left, top, width, height] = area(&h, "thread-preview").unwrap();
    let [x, y, w, row_height] = area(&h, "channel-2101").unwrap();
    assert_eq!(top, y);
    assert!(left > x + w && left + width <= 720.0 && top >= 0.0 && top + height <= 480.0);
    h.rt.pointer_move((x + w + left) / 2.0, y + row_height / 2.0);
    h.rt.frame(0.1);
    h.point_at("active-thread-2110");
    h.rt.frame(0.5);
    assert!(posted(&h.rt, "GET", "/channels/2110/messages?limit=50").is_empty());
    h.click("active-thread-2110");
    h.frames_until(|rt| rt.find("msg-3102").is_some());
    assert!(h.rt.find("thread-preview").is_none());
}

#[test]
fn see_all_stays_open_away_from_the_parent_until_selection() {
    let mut h = demo();
    preview(&mut h);
    assert!(h.rt.find("active-thread-2111").is_none());
    h.click("threads-see-all");
    h.rt.pointer_move(1.0, 1.0);
    h.rt.frame(0.5);
    assert!(h.rt.find("all-threads").is_some());
    assert!(h.rt.find("active-thread-2114").is_none());
    assert!(h.rt.find("active-thread-2115").is_none());
    h.click("active-thread-2111");
    assert_eq!(
        h.state().client().unwrap().channel,
        Some(ChannelId::new(2111))
    );
    assert!(h.rt.find("all-threads").is_none());
    h.frames_until(|rt| rt.find("channel-2111").is_some());
    assert!(
        !h.state()
            .client()
            .unwrap()
            .session
            .cache()
            .is_joined(ChannelId::new(2111))
    );
    servers::fake(h.state()).dispatch(
        "THREAD_UPDATE",
        json!({
            "id": "2111", "type": 11, "parent_id": "2101", "name": "Closed topic",
            "guild_id": "2000", "thread_metadata": {"archived": true},
        }),
    );
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .snapshot
            .channel
            .as_ref()
            .is_some_and(|channel| channel.title == "Closed topic")
    });
    assert!(h.rt.find("channel-2111").is_some());
    h.click("channel-2101");
    h.frames_until(|rt| rt.find("channel-2111").is_none());
}

#[test]
fn leaving_the_channel_and_preview_dismisses_it() {
    let mut h = in_general();
    preview(&mut h);
    h.point_at("channel-2102");
    h.rt.frame(0.5);
    assert!(h.rt.find("thread-preview").is_none());
    preview(&mut h);
    h.change(|s| s.select_channel(ChannelId::new(2102)));
    h.rt.frame(0.0);
    assert!(h.rt.find("thread-preview").is_none());
}
